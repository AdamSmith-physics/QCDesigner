OPENQASM 2.0;
include "qelib1.inc";
gate cx_o0 q0,q1 { x q0; cx q0,q1; x q0; }
gate cz_o0 q0,q1 { x q0; cz q0,q1; x q0; }
gate cp_o0(param0) q0,q1 { x q0; cp(0.6) q0,q1; x q0; }
gate ccx_o2 q0,q1,q2 { x q0; ccx q0,q1,q2; x q0; }
gate mcx q0,q1,q2,q3 { h q3; p(pi/8) q0; p(pi/8) q1; p(pi/8) q2; p(pi/8) q3; cx q0,q1; p(-pi/8) q1; cx q0,q1; cx q1,q2; p(-pi/8) q2; cx q0,q2; p(pi/8) q2; cx q1,q2; p(-pi/8) q2; cx q0,q2; cx q2,q3; p(-pi/8) q3; cx q1,q3; p(pi/8) q3; cx q2,q3; p(-pi/8) q3; cx q0,q3; p(pi/8) q3; cx q2,q3; p(-pi/8) q3; cx q1,q3; p(pi/8) q3; cx q2,q3; p(-pi/8) q3; cx q0,q3; h q3; }
gate mcx_o2 q0,q1,q2,q3 { x q0; x q2; mcx q0,q1,q2,q3; x q0; x q2; }
qreg q[4];
h q[0];
h q[1];
h q[2];
h q[3];
cx_o0 q[0],q[1];
cz_o0 q[1],q[2];
cp_o0(0.6) q[2],q[3];
ccx_o2 q[0],q[1],q[2];
mcx_o2 q[0],q[1],q[2],q[3];