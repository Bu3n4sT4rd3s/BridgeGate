# How it works

The path of a frame from the host PC to the player's screen, and what Bridge;Gate does when the network falls short.

[← Back to the main page](../README.md) · [Español](es/como-funciona.md)

**Contents**

- [The path of a frame](#the-path-of-a-frame)
- [Handling a bad network](#handling-a-bad-network)
- [Rooms with several players](#rooms-with-several-players)
- [Experimental techniques](#experimental-techniques): [skeleton](#skeleton), [sharpness](#sharpness) and [still text](#still-text)
- [Testing method](#testing-method)

## The path of a frame

<p align="center"><img src="camino-imagen.png" alt="The path of a frame: capture, encoding, sending, network, decoding and screen; controls and voice travel the other way" width="100%"></p>

1. **Connection.** Both devices try every possible route at once and choose the best: the local network, a direct internet connection or, as a last resort, the relay server.
2. **Capture.** The host captures only the game window. The frame stays in graphics memory, without unnecessary copies.
3. **Encoding.** The graphics card compresses each frame. NVIDIA cards use a custom encoder for HEVC and H.264; the rest use the one each manufacturer provides.
4. **Sending.** The packets of each frame are spread over time instead of being sent all at once, since bursts saturate Wi-Fi networks and cause losses. They travel over UDP, encrypted with ChaCha20-Poly1305.
5. **Decoding and display.** The client's graphics card decodes the video and always shows the most recent frame. If several pile up, it discards the older ones so as not to add delay.
6. **Return path.** Controllers, keyboard, mouse and microphone travel the other way.

## Handling a bad network

<p align="center"><img src="mala-red.png" alt="Four situations: lost packets are rebuilt, a lost frame resumes from the last good one, a full network lowers the bitrate, and a short pause does not lower the quality" width="100%"></p>

| Situation | Response |
|---|---|
| **Packets are lost** | They are rebuilt from the repair data sent with each frame (Reed-Solomon codes), without requesting them again. |
| **A whole frame is lost** | With the NVIDIA encoder and HEVC, the next one is computed from the last frame received correctly. This avoids sending a full frame, which is much larger. |
| **The network is saturated** | Accumulated delay is measured continuously. When it grows, the bitrate is reduced and, if necessary, the resolution. Both recover afterwards. |
| **The network stops for a moment** | Short pauses, common on mobile networks, are told apart from saturation and do not lower the quality. |
| **A command or message is lost** | Room commands and chat messages are numbered and repeated until confirmed. Each one is carried out only once. |
| **The picture arrives at a lower resolution** | NVIDIA RTX and Intel graphics upscale it with their smart upscaling. |
| **The host's graphics card hangs** | A watchdog detects it within seconds and restarts the capture. |

## Rooms with several players

<p align="center"><img src="jugar-juntos.png" alt="Several guests: the host encodes once and sends to everyone or, with limited upload, to one guest who relays it to the rest" width="100%"></p>

- **Shared encoding.** People watching the same game share capture and encoding, so adding a guest barely increases the load on the graphics card.
- **Independent quality.** If a guest's connection is much worse, they receive a separate video and do not affect the rest.
- **Relay between guests.** If the host's upload cannot serve everyone, one of the guests relays the encrypted video to the others. Anyone who is worse off this way returns automatically to the direct connection.

## Experimental techniques

> [!NOTE]
> The **skeleton** is included in the Windows version, turned off. **Sharpness** and **still text** are not yet part of the downloadable version.

At low bitrates, conventional video forces a choice between smoothness and definition. These three techniques work together to keep both.

### Skeleton

**Goal: keep the picture moving when the video is late.**

<p align="center"><img src="esqueleto.png" alt="Skeleton: when frames of the normal video are missing, they are filled in using the motion of a reduced version that does arrive" width="100%"></p>

Alongside the normal video, or *detail*, a very small version of each frame is sent, the *skeleton*: 480×270 pixels and between 100 and 200 kbps. Because of its size it usually fits in a single packet, which is sent with priority and in duplicate.

If the detail arrives on time, the skeleton is not shown. If it is late, an intermediate frame is built:

1. The motion of the scene is computed from the latest skeletons.
2. That motion is applied, area by area, to the last sharp frame.
3. New areas, with no match, are filled in with the upscaled skeleton.

The result is a slightly less defined picture for a moment, but one that keeps moving.

<p align="center"><img src="resultados.png" alt="Stutters without and with skeleton: 2 and 0 with moderate loss, 8 and 1 with heavy loss, 17 and 0 in a game's menu" width="100%"></p>

| Test | Without skeleton | With skeleton |
|---|---|---|
| Moderate loss (15 s) | 2 stutters · 0.4 s frozen | 0 stutters |
| Heavy loss (15 s) | 8 stutters · 1.4 s frozen | 1 stutter · 0.1 s frozen |
| Commercial game in its menu, heavy loss (30 s) | 17 stutters · 3.3 s frozen | 0 stutters |

<sub>Two PCs connected over the internet, with induced packet loss. Each row compares two consecutive stretches of the same connection. A stutter is any interval of more than 100 ms without a new frame.</sub>

**Limitations.** If the network cuts out completely, the skeleton does not arrive either. That is why the improvement is smaller on mobile data and not always noticeable.

### Sharpness

**Goal: more definition at the same bitrate.**

<p align="center"><img src="nitidez.png" alt="Sharpness: the video shrinks less, is upscaled better and spreads the bitrate better" width="100%"></p>

At low bitrates, excessive compression and simple upscaling are what degrade the picture most. Sharpness acts on three points:

- **Resolution.** The video is reduced less than before for the same bitrate.
- **Upscaling.** A bicubic filter and limited edge sharpening are applied, which avoids halos.
- **Bitrate distribution.** More complex frames can take up a little more. The skeleton covers the extra wait.

Compared with the original video, at 1 Mbps and with packet loss, the proportion of fine detail preserved went from 0.29 to 0.45 and from 0.39 to 0.54 in two scenes, and stayed at 0.40 in a third.

**Cost.** On a laptop with modest graphics, in full screen, about 7 ms of GPU time per frame; at 60 fps, between 3 and 4 ms of additional delay. If the graphics card cannot keep up, sharpening is turned off first and then the whole feature.

### Still text

**Goal: keep HUDs and menus readable even at 0.5 Mbps.**

<p align="center"><img src="textos-quietos.png" alt="Still text: areas that do not change, such as health or ammo, are sent only once at full size" width="100%"></p>

Health, ammo or objectives tend to stay still, but the video compresses them over and over until they blur. This technique divides the screen into 32×32-pixel areas. When an area stops changing, it is sent **only once** at full resolution and stays on screen until it changes again.

<p align="center"><img src="textos-comparacion.png" alt="Objectives panel at 0.5 Mbps: without still text the small print is unreadable; with it, it can be read" width="100%"></p>

<sub>Enlarged panel from Bridge;Gate's test application, at 0.5 Mbps. The text is in Spanish. Both images have sharpness turned on.</sub>

**Limitations.** It does not improve text next to moving elements. For now it only works with a single guest and a direct connection.

### Discarded alternatives

| Alternative | Reason |
|---|---|
| Two videos, one for the background and one for detail | Duplicates part of the data. |
| Encoding half of the frames and generating the rest | Improves some games and worsens others. |
| Accumulating detail from previous frames | No noticeable improvement. |
| Continuous signals to keep the mobile network awake | Does not prevent the pauses. |

## Testing method

- **Automated tests.** They check each component (protocol, quality control, recovery) before every release.
- **Simulated network.** It always reproduces the same adverse conditions, to compare two versions on equal terms.
- **Cross test.** Two real PCs connect to each other, over the local network or the internet, and check some 80 functions: connection, games, controllers, chat, guests, files and screenshots, among others. They also measure delay and stutters.

<sub>The results come from a small number of tests on specific devices. They are indicative and do not guarantee the same behavior on other devices or networks.</sub>
