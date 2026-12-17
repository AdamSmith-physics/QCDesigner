OPENQASM 3.0;
// Exported by QCDesigner. q[k] is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
// c[0] is circuit wire 1 (counted from 1).
// c[1] is circuit wire 3 (counted from 1).
include "stdgates.inc";

qubit[5] q;
bit[2] c;

h q[0];
x q[1];
y q[2];
z q[3];
s q[4];
t q[0];
cx q[0], q[1];
ccx q[0], q[1], q[2];
ctrl(3) @ x q[4], q[3], q[2], q[0];
swap q[0], q[2];
cz q[3], q[1];
c[0] = measure q[0];
c[1] = measure q[2];
reset q[2];
