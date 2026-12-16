OPENQASM 3.0;
// Exported by QCDesigner. q[k] is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
// c[0] is circuit wire 4 (counted from 1).
include "stdgates.inc";

qubit[3] q;
bit[1] c;

c[0] = measure q[1];
if (c[0]) {
    x q[0];
}
if (c[0]) {
    z q[2];
}
