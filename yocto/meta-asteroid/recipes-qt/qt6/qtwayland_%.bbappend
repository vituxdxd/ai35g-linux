FILESEXTRAPATHS:prepend := "${THISDIR}/${PN}:"
DEPENDS += " libdrm virtual/egl"
SRC_URI += "file://0001-Fix-libhybris-egl-server-compilation.patch"

