# Exported by QCDesigner. Qubit k is the k-th quantum wire from the top (counting from 0), with the exceptions listed below.
# Classical bit 0 is circuit wire 4 (counted from 1).
# Qiskit's measurement count bitstrings are little-endian: the rightmost character is classical bit 0.
from qiskit import QuantumCircuit

qc = QuantumCircuit(3, 1)

qc.measure(1, 0)
with qc.if_test((qc.clbits[0], 1)):
    qc.x(0)
with qc.if_test((qc.clbits[0], 1)):
    qc.z(2)
