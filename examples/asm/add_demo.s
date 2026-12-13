# Add demo: small and linear, made for stepping through with the
# interactive debugger (riscfree-cli --interactive) or the GUI's F7.
# Prints 12 and exits.
.text
.globl main
main:
    li   a0, 5        # a0 = 5
    li   a1, 7        # a1 = 7
    add  a2, a0, a1   # a2 = 12
    li   a7, 1        # PrintInt
    ecall             # prints a2
    li   a7, 10       # Exit
    ecall
