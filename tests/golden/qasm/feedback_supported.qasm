OPENQASM 3.0;
// Exported by QCDesigner. Qubit order: the top wire of the circuit is q[0], the next wire q[1], and so on.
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
