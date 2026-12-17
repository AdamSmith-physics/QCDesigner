# Exported by QCDesigner. Qubit k is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
# Classical bit 0 is circuit wire 1 (counted from 1).
# Classical bit 1 is circuit wire 2 (counted from 1).
# Qiskit's measurement count bitstrings are little-endian: the rightmost character is classical bit 0.
from qiskit import QuantumCircuit

qc = QuantumCircuit(3, 2)

qc.measure(0, 0)
qc.measure(1, 1)
qc.reset(0)
qc.h(0)
qc.reset(1)
qc.x(1)
