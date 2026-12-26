# LICENSE_FLAGS_ACCEPTED="commercial" (needed for gstreamer1.0-libav/ffmpeg)
# auto-enables QtMultimedia's ffmpeg plugin, which tries to compile X11
# surface capture on this Wayland/EGLFS target without X11 headers.
PACKAGECONFIG:remove = "ffmpeg"
