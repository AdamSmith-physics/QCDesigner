# Exported by QCDesigner. Qubit k is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
# Classical bit 0 is circuit wire 3 (counted from 1).
# Qiskit's measurement count bitstrings are little-endian: the rightmost character is classical bit 0.
from qiskit import QuantumCircuit

qc = QuantumCircuit(2, 1)

qc.h(0)
qc.cx(0, 1)
qc.measure(0, 0)
qc.measure(1, 0)
