# ai35g: expose maintainer/SoC/CPU/GPU/IMEI in the About page and make the flat mesh background static by default
FILESEXTRAPATHS:prepend := "${THISDIR}/files:"
SRC_URI += "file://0001-about-add-maintainer-cpu-gpu-imei.patch"
SRC_URI += "file://0002-ai35g-disable-flatmesh-animation-by-default.patch"
