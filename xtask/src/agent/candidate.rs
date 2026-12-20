//! Admission for the existing CI job. Development queues squash task
//! commits. Stable promotions preserve both tips as merge parents.

use std::{env, fs, path::Path};

use serde_json::Value as Json;

use super::{DEV, git::Git, record::TaskName, remote_dev};

struct Checkout<'a> {
    sha: &'a str,
    reference: &'a str,
    parents: &'a [&'a str],
    main: &'a str,
    dev: Option<&'a str>,
}

impl Checkout<'_> {
    fn verify(&self, event: &str, data: &Json, queue: &Json) -> Result<(), &'static str> {
        let repo = &data["repository"];
        let default = repo["default_branch"].as_str();
        // Keep the existing queue usable to land this change. Even restoring
        // main as the default cannot reopen the old route while dev exists.
        let bootstrap = default == Some("main") && self.dev.is_none();
        let active = default == Some(DEV) && self.dev.is_some();
        let valid = match (event, self.parents) {
            ("pull_request", [base, head]) => {
                let pr = &data["pull_request"];
                let target = &pr["base"];
                let source = &pr["head"];
                let task = source["ref"]
                    .as_str()
                    .and_then(TaskName::of_branch)
                    .is_some();
                let route = match target["ref"].as_str() {
                    Some(DEV) if active => task && self.dev == Some(*base),
                    Some("main") if bootstrap => task && *base == self.main,
                    Some("main") if active => {
                        *base == self.main
                            && self.dev == Some(*head)
                            && source["ref"] == DEV
                            && source["repo"]["id"] == repo["id"]
                    }
                    _ => false,
                };
                route
                    && repo["id"].is_u64()
                    && target["repo"]["id"] == repo["id"]
                    && target["sha"] == *base
                    && source["sha"] == *head
                    && pr["number"].is_u64()
                    && self.reference == format!("refs/pull/{}/merge", pr["number"])
            }
            ("merge_group", parents) => {
                let group = &data["merge_group"];
                let route = match (group["base_ref"].as_str(), parents) {
                    // A queued task can follow another queued commit.
                    (Some("refs/heads/dev"), [base]) if active => {
                        group["base_sha"] == *base || group["base_sha"].as_str() == self.dev
                    }
                    (Some("refs/heads/main"), [base]) if bootstrap => group["base_sha"] == *base,
                    (Some("refs/heads/main"), [base, head]) if active => {
                        *base == self.main
                            && self.dev == Some(*head)
                            && group["base_sha"] == *base
                            && self.promotion(queue, repo)
                    }
                    _ => false,
                };
                route
                    && data["action"] == "checks_requested"
                    && group["head_ref"] == self.reference
                    && group["head_sha"] == self.sha
            }
            _ => false,
        };
        valid
            .then_some(())
            .ok_or("unexpected route, stale inputs or wrong merge candidate")
    }

    // A merge_group event alone gives no authority for the source branch.
    // Bind the sole stable entry to the live PR and the queued combination.
    fn promotion(&self, snapshot: &Json, repo: &Json) -> bool {
        let entries = &snapshot["mergeQueue"]["entries"];
        let entry = &entries["nodes"][0];
        let pr = &entry["pullRequest"];
        snapshot["nameWithOwner"].is_string()
            && snapshot["nameWithOwner"] == repo["full_name"]
            && snapshot["defaultBranchRef"]["name"] == DEV
            && entries["totalCount"] == 1
            && entry["baseCommit"]["oid"] == self.main
            && entry["headCommit"]["oid"] == self.sha
            && pr["state"] == "OPEN"
            && pr["isDraft"] == false
            && pr["isCrossRepository"] == false
            && pr["baseRefName"] == "main"
            && pr["baseRefOid"] == self.main
            && pr["headRefName"] == DEV
            && pr["headRefOid"].as_str() == self.dev
            && snapshot["dev"]["target"]["oid"].as_str() == self.dev
            && pr["reviewDecision"] == "APPROVED"
    }
}

pub fn run() -> Result<u8, String> {
    let get = |key| env::var(key).map_err(|_| format!("missing {key}"));
    let read = |file: &Path| -> Result<Json, String> {
        serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    };
    let event = get("GITHUB_EVENT_NAME")?;
    let data = read(Path::new(&get("GITHUB_EVENT_PATH")?))?;
    let git = Git::default();
    let dir = Path::new(".");
    let identity = git.line(dir, &["log", "-1", "--format=%H %T %P"])?;
    let fields = identity.split_whitespace().collect::<Vec<_>>();
    let [sha, tree, parents @ ..] = fields.as_slice() else {
        return Err("missing checkout".into());
    };
    if *sha != get("GITHUB_SHA")? {
        return Err("checkout differs from the event SHA".into());
    }
    let main = git
        .commit(dir, "refs/remotes/origin/main")?
        .ok_or("missing origin/main")?;
    let dev = git.commit(dir, &remote_dev())?;
    let queue = if event == "merge_group"
        && data["merge_group"]["base_ref"] == "refs/heads/main"
        && dev.is_some()
    {
        read(&Path::new(&get("RUNNER_TEMP")?).join("main-queue.json"))?
    } else {
        Json::Null
    };
    println!("Candidate {sha} tree {tree} parents {}", parents.join(" "));
    Checkout {
        sha,
        reference: &get("GITHUB_REF")?,
        parents,
        main: &main,
        dev: dev.as_deref(),
    }
    .verify(&event, &data, &queue)?;
    if let Some(dev) = dev {
        if data["pull_request"]["base"]["ref"] == "main"
            || data["merge_group"]["base_ref"] == "refs/heads/main"
        {
            // A clean merge can still retain a change unique to stable.
            if !git.test(dir, &["diff", "--quiet", sha, &dev, "--"])? {
                return Err("the proposed stable tree differs from dev".into());
            }
        } else if event == "merge_group"
            && !git.test(dir, &["merge-base", "--is-ancestor", &dev, "HEAD^"])?
        {
            return Err("the queue candidate does not include current dev".into());
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_current_same_repository_dev_can_promote() {
        let mut pr = json!({
            "repository": {"id": 1, "default_branch":"dev"},
            "pull_request":{"number": 2, "base":{"ref":"main","sha":"b","repo":{"id":1}},
                             "head":{"ref":"dev","sha":"h","repo":{"id":1}}}
        });
        let mut c = Checkout {
            sha: "test",
            reference: "refs/pull/2/merge",
            parents: &["b", "h"],
            main: "b",
            dev: Some("h"),
        };
        let check = |c: &Checkout, pr: &Json| c.verify("pull_request", pr, &Json::Null).is_ok();
        assert!(check(&c, &pr));
        c.parents = &["h", "b"];
        assert!(!check(&c, &pr));
        c.parents = &["b", "h"];
        c.dev = Some("new");
        assert!(!check(&c, &pr));
        c.dev = Some("h");
        pr["pull_request"]["head"]["repo"]["id"] = json!(2);
        assert!(!check(&c, &pr));
        pr["pull_request"]["head"]["ref"] = json!("task/example");
        assert!(!check(&c, &pr));
        pr["repository"]["default_branch"] = json!("main");
        assert!(!check(&c, &pr));
        c.dev = None;
        assert!(check(&c, &pr)); // A public contribution during bootstrap.
        c.dev = Some("b");
        pr["pull_request"]["base"]["ref"] = json!("dev");
        assert!(!check(&c, &pr)); // Submissions are frozen during cutover.
        pr["repository"]["default_branch"] = json!("dev");
        assert!(check(&c, &pr));
    }

    #[test]
    fn queued_promotion_requires_the_single_current_approved_entry() {
        let event = json!({
            "action":"checks_requested", "repository":{"default_branch":"dev", "full_name":"example/project"},
            "merge_group":{"head_sha":"q","head_ref":"queue","base_ref":"refs/heads/main","base_sha":"b"}
        });
        let queue = json!({"nameWithOwner":"example/project", "defaultBranchRef":{"name":"dev"},
        "dev":{"target":{"oid":"h"}}, "mergeQueue":{"entries":{"totalCount":1,"nodes":[{
            "baseCommit":{"oid":"b"},"headCommit":{"oid":"q"},
            "pullRequest":{"state":"OPEN","isDraft":false,"isCrossRepository":false,
            "baseRefName":"main","baseRefOid":"b","headRefName":"dev","headRefOid":"h","reviewDecision":"APPROVED"}
        }]}}});
        let mut c = Checkout {
            sha: "q",
            reference: "queue",
            parents: &["b", "h"],
            main: "b",
            dev: Some("h"),
        };
        assert!(c.verify("merge_group", &event, &queue).is_ok());
        assert!(c.verify("merge_group", &event, &Json::Null).is_err());
        for parents in [&["b"][..], &["h", "b"], &["b", "old"], &["b", "h", "extra"]] {
            c.parents = parents;
            assert!(c.verify("merge_group", &event, &queue).is_err());
        }
        c.parents = &["b", "h"];
        for path in [
            "/defaultBranchRef/name",
            "/dev/target/oid",
            "/mergeQueue/entries/totalCount",
            "/mergeQueue/entries/nodes/0/headCommit/oid",
            "/mergeQueue/entries/nodes/0/pullRequest/reviewDecision",
            "/mergeQueue/entries/nodes/0/pullRequest/headRefName",
            "/mergeQueue/entries/nodes/0/pullRequest/headRefOid",
            "/mergeQueue/entries/nodes/0/pullRequest/isCrossRepository",
        ] {
            let mut changed = queue.clone();
            *changed.pointer_mut(path).unwrap() = Json::Null;
            assert!(c.verify("merge_group", &event, &changed).is_err(), "{path}");
        }
        let mut dev = event;
        dev["merge_group"]["base_ref"] = json!("refs/heads/dev");
        assert!(c.verify("merge_group", &dev, &Json::Null).is_err());
        c.parents = &["b"];
        assert!(c.verify("merge_group", &dev, &Json::Null).is_ok());
        dev["merge_group"]["base_sha"] = json!("h"); // Behind an earlier queued commit.
        assert!(c.verify("merge_group", &dev, &Json::Null).is_ok());
        dev["merge_group"]["base_sha"] = json!("stale");
        assert!(c.verify("merge_group", &dev, &Json::Null).is_err());
        dev["merge_group"]["base_sha"] = json!("b");
        dev["merge_group"]["head_sha"] = json!("h");
        assert!(c.verify("merge_group", &dev, &Json::Null).is_err());
    }
}
