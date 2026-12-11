FROM archlinux:latest
RUN pacman -Syu --noconfirm --needed qt6-base qt6-multimedia qt6-svg mesa vulkan-swrast vulkan-icd-loader xorg-server-xvfb imagemagick sdl2-compat libpulse alsa-lib openssl gtk3 && pacman -Scc --noconfirm
RUN pacman -Sy --noconfirm --needed xdotool && pacman -Scc --noconfirm
