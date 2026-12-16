OPENQASM 3.0;
// Exported by QCDesigner. Qubit order: the top wire of the circuit is q[0], the next wire q[1], and so on.
// c[0] is circuit wire 3 (counted from 1).
include "stdgates.inc";

qubit[2] q;
bit[1] c;

h q[0];
cx q[0], q[1];
c[0] = measure q[0];
c[0] = measure q[1];
