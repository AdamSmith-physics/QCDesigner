# Exported by QCDesigner. Qubit k is the k-th quantum wire from the top (counting from 0).
# Qiskit's measurement count bitstrings are little-endian: the rightmost character is classical bit 0.
from qiskit import QuantumCircuit

qc = QuantumCircuit(2, 0)

qc.h(0)
qc.cx(0, 1)
