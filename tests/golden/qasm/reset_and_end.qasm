OPENQASM 3.0;
// Exported by QCDesigner. q[k] is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
// c[0] is circuit wire 1 (counted from 1).
// c[1] is circuit wire 2 (counted from 1).
include "stdgates.inc";

qubit[3] q;
bit[2] c;

c[0] = measure q[0];
c[1] = measure q[1];
reset q[0];
h q[0];
reset q[1];
x q[1];
