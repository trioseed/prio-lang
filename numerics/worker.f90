module kernels
  use iso_fortran_env, only: real64
  implicit none
contains
  subroutine multiply(a, b, c)
    real(real64), intent(in) :: a(:,:), b(:,:)
    real(real64), intent(out) :: c(:,:)
    c = matmul(a,b)
  end subroutine
end module

program worker
  use kernels
  use iso_fortran_env, only: input_unit, int64, iostat_eor, iostat_end
  use ieee_arithmetic
  implicit none
  integer(int64) :: m, k, n
  integer :: i, j, status
  character :: extra
  real(real64), allocatable :: a(:,:), b(:,:), c(:,:)

  if (.not. ieee_support_standard(0.0_real64)) error stop 1
  if (digits(0.0_real64) /= 53 .or. radix(0.0_real64) /= 2) error stop 1
  call ieee_set_rounding_mode(ieee_nearest)
  call ieee_set_underflow_mode(.true.)
  if (record(12) /= '1 matmul_f64') error stop 2
  m = dimension_value()
  k = dimension_value()
  n = dimension_value()
  if (max(m*k,k*n,m*n) > 65536 .or. m*k*n > 16777216) error stop 3
  allocate(a(m,k),b(k,n),c(m,n))
  call matrix(a)
  call matrix(b)
  read(input_unit,'(a)',advance='no',iostat=status) extra
  if (status /= iostat_end) error stop 2
  call multiply(a,b,c)
  if (.not. all(ieee_is_finite(c))) then
    print '(a)', '1 numerical'
  else
    print '(a)', '1 ok'
    print '(z8.8)', m,n
    do j=1,size(c,2)
      do i=1,size(c,1)
        print '(z16.16)', transfer(c(i,j),0_int64)
      end do
    end do
  end if
contains
  function record(width) result(line)
    integer, intent(in) :: width
    character(width) :: line
    character(width+1) :: buffer
    integer :: count, code
    read(input_unit,'(a)',advance='no',size=count,iostat=code) buffer
    if (code /= iostat_eor .or. count /= width) error stop 2
    line = buffer(:width)
  end function

  function hex(width) result(bits)
    integer, intent(in) :: width
    character(width) :: line
    integer(int64) :: bits
    line = record(width)
    if (verify(line,'0123456789ABCDEF') /= 0) error stop 2
    read(line,'(z16)') bits
  end function

  function dimension_value() result(d)
    integer(int64) :: d
    d = hex(8)
    if (d < 1 .or. d > 65536) error stop 3
  end function

  subroutine matrix(x)
    real(real64), intent(out) :: x(:,:)
    integer :: row, col
    do col=1,size(x,2)
      do row=1,size(x,1)
        x(row,col) = transfer(hex(16),0.0_real64)
        if (.not. ieee_is_finite(x(row,col))) error stop 2
      end do
    end do
  end subroutine
end program
