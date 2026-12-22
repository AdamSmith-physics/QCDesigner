OPENQASM 3.0;
include "stdgates.inc";
gate cx_o0 _gate_q_0, _gate_q_1 {
  x _gate_q_0;
  cx _gate_q_0, _gate_q_1;
  x _gate_q_0;
}
gate cz_o0 _gate_q_0, _gate_q_1 {
  x _gate_q_0;
  cz _gate_q_0, _gate_q_1;
  x _gate_q_0;
}
gate cp_o0(p0) _gate_q_0, _gate_q_1 {
  x _gate_q_0;
  cp(p0) _gate_q_0, _gate_q_1;
  x _gate_q_0;
}
gate ccx_o2 _gate_q_0, _gate_q_1, _gate_q_2 {
  x _gate_q_0;
  ccx _gate_q_0, _gate_q_1, _gate_q_2;
  x _gate_q_0;
}
gate mcx _gate_q_0, _gate_q_1, _gate_q_2, _gate_q_3 {
  h _gate_q_3;
  p(pi/8) _gate_q_0;
  p(pi/8) _gate_q_1;
  p(pi/8) _gate_q_2;
  p(pi/8) _gate_q_3;
  cx _gate_q_0, _gate_q_1;
  p(-pi/8) _gate_q_1;
  cx _gate_q_0, _gate_q_1;
  cx _gate_q_1, _gate_q_2;
  p(-pi/8) _gate_q_2;
  cx _gate_q_0, _gate_q_2;
  p(pi/8) _gate_q_2;
  cx _gate_q_1, _gate_q_2;
  p(-pi/8) _gate_q_2;
  cx _gate_q_0, _gate_q_2;
  cx _gate_q_2, _gate_q_3;
  p(-pi/8) _gate_q_3;
  cx _gate_q_1, _gate_q_3;
  p(pi/8) _gate_q_3;
  cx _gate_q_2, _gate_q_3;
  p(-pi/8) _gate_q_3;
  cx _gate_q_0, _gate_q_3;
  p(pi/8) _gate_q_3;
  cx _gate_q_2, _gate_q_3;
  p(-pi/8) _gate_q_3;
  cx _gate_q_1, _gate_q_3;
  p(pi/8) _gate_q_3;
  cx _gate_q_2, _gate_q_3;
  p(-pi/8) _gate_q_3;
  cx _gate_q_0, _gate_q_3;
  h _gate_q_3;
}
gate mcx_o2 _gate_q_0, _gate_q_1, _gate_q_2, _gate_q_3 {
  x _gate_q_0;
  x _gate_q_2;
  mcx _gate_q_0, _gate_q_1, _gate_q_2, _gate_q_3;
  x _gate_q_0;
  x _gate_q_2;
}
qubit[4] q;
h q[0];
h q[1];
h q[2];
h q[3];
cx_o0 q[0], q[1];
cz_o0 q[1], q[2];
cp_o0(0.6) q[2], q[3];
ccx_o2 q[0], q[1], q[2];
mcx_o2 q[0], q[1], q[2], q[3];
