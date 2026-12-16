OPENQASM 3.0;
// Exported by QCDesigner. q[k] is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
include "stdgates.inc";

qubit[2] q;

h q[0];
cx q[0], q[1];
