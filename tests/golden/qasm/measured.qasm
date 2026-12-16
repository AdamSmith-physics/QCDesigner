OPENQASM 3.0;
// Exported by QCDesigner. q[k] is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
// c[0] is circuit wire 3 (counted from 1).
include "stdgates.inc";

qubit[2] q;
bit[1] c;

h q[0];
cx q[0], q[1];
c[0] = measure q[0];
c[0] = measure q[1];
