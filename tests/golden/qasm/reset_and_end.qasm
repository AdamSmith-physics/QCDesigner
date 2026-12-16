OPENQASM 3.0;
// Exported by QCDesigner. Qubit order: the top wire of the circuit is q[0], the next wire q[1], and so on.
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
