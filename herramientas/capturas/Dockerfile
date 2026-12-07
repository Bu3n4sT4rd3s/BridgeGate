# Imagen para las capturas del README (herramientas/capturas/capturas.sh): puente-comprobar + Mesa, Xvfb, ffmpeg y rsvg.
FROM puente-comprobar
RUN apt-get update -qq && apt-get install -y -qq libgl1-mesa-dri libgl1 libegl1 libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 libx11-xcb1 libwayland-client0 libwayland-egl1 >/dev/null && rm -rf /var/lib/apt/lists/*
RUN apt-get update -qq && apt-get install -y -qq xvfb x11-utils >/dev/null && rm -rf /var/lib/apt/lists/*
RUN apt-get update -qq && apt-get install -y -qq ffmpeg >/dev/null && rm -rf /var/lib/apt/lists/*
RUN apt-get update -qq && apt-get install -y -qq librsvg2-bin fonts-dejavu >/dev/null && rm -rf /var/lib/apt/lists/*
