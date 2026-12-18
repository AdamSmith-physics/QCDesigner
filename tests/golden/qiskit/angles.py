# Exported by QCDesigner. Qubit k is the k-th quantum wire from the top (counting from 0).
# Qiskit's measurement count bitstrings are little-endian: the rightmost character is classical bit 0.
from qiskit import QuantumCircuit

qc = QuantumCircuit(3, 0)

qc.rx(1.5707963267948966, 0)
qc.sdg(1)
qc.cp(0.7853981633974483, 0, 1)
qc.rxx(0.5, 0, 2)
qc.ccx(0, 1, 2)
