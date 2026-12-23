<p align="center">
  <img src="docs/banner.png" alt="Bridge;Gate: play your PC games from Windows, Mac, Android or PS Vita" width="100%">
</p>

<p align="center"><strong>English</strong> · <a href="README.es.md">Español</a></p>

<p align="center">
  <a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest"><img alt="Download" src="https://img.shields.io/badge/DOWNLOAD-LATEST%20VERSION-f2f0eb?style=for-the-badge&labelColor=141414"></a>
  <a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/Bu3n4sT4rd3s/BridgeGate/build.yml?label=BUILD&style=for-the-badge&labelColor=141414&color=3a3a3a"></a>
  <a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest"><img alt="Downloads" src="https://img.shields.io/github/downloads/Bu3n4sT4rd3s/BridgeGate/total?label=DOWNLOADS&style=for-the-badge&labelColor=141414&color=3a3a3a"></a>
</p>

<p align="center">
  <a href="#what-it-is">What it is</a> ·
  <a href="#platforms">Platforms</a> ·
  <a href="#rooms">Rooms</a> ·
  <a href="#screens">Screens</a> ·
  <a href="#security-and-privacy">Security</a> ·
  <a href="docs/how-it-works.md">How it works</a> ·
  <a href="docs/troubleshooting.md">Troubleshooting</a> ·
  <a href="#for-developers">Developers</a>
</p>

<p align="center">
  <img src="docs/demo.gif" alt="Bridge;Gate: menu, library and profile" width="800">
</p>

## What it is

Bridge;Gate is a remote play application. The PC where your games are installed acts as the **host**: it runs the game and sends picture and sound in real time to another device, which sends back controller, keyboard and mouse input. It works on your local network and over the internet.

It is also built for playing together. Several people can connect to the same host, each from their own device and with their own virtual controller, so games with local multiplayer can be played remotely.

## Platforms

<p align="center"><img src="docs/tecnico.png" alt="Architecture: the Windows host PC captures the game and sends video and audio over encrypted UDP to Windows, Mac, Android and PS Vita, which send back controllers, keyboard, mouse and microphone; the server handles accounts and pairing" width="100%"></p>

| Platform | Host | Client | Notes |
|---|:---:|:---:|---|
| **Windows** | Yes | Yes | Every feature. |
| **Mac** (Apple Silicon) | — | Yes | Access to your PCs and your friends' rooms. |
| **Android** · beta | — | Yes | Landscape, with touch controls or a controller. |
| **PS Vita** · beta | — | Yes | The console acts as the controller. |

They all share the same account, with your devices, friends, profile and settings.

## Rooms

A room is where several people play together on the same host PC.

<p align="center"><img src="docs/sesion.png" alt="Room: several people play at once on the same host PC, each with their own controller, while others watch as spectators" width="100%"></p>

| | |
|---|---|
| **Players** | Up to 8, each with their own virtual controller. Controllers are always assigned in order (P1, P2, P3…). |
| **Spectators** | They watch and listen without taking part. |
| **Admin** | Picks the game, assigns the seats and decides who uses the keyboard and mouse. Can lock controllers and kick players. |
| **Access** | By invitation, with a code or on request. |
| **Communication** | Chat, and votes to change the game or kick someone. |
| **Local room** | The host plays at their own PC and the others connect remotely. |

## Features

**Library.** Brings together installed games, Steam and Epic games, and those of the emulators on the PC. If several emulators have the same game, it appears once and you choose which one opens it.

**Access control.** You decide who can come into your PC and what they can do: open games, view the desktop, at what times and for how long.

**Remote power-on.** Compatible PCs that have been set up for it can be turned on from another device.

**Room menu.** `Ctrl+Shift+O` opens players, chat, controllers and quality without leaving the game.

**Screenshots and clips.** Save a screenshot (`Ctrl+Shift+P`) or the last few seconds as a video (`Ctrl+Shift+G`), without starting a recording beforehand.

**Profile.** Levels, badges, tasks, a ranking among friends and hours played, including those from Steam and RetroAchievements if you link your accounts. Optionally, it shows your activity on Discord.

## Picture and sound

- **Hardware encoding.** H.264, HEVC or AV1, depending on the graphics cards at both ends. NVIDIA cards use a custom encoder, compatible with drivers from version 522.
- **Adaptive quality.** Resolution, frame rate and bitrate adjust to the network. They can also be set by hand for each PC.
- **Smart upscaling.** When the picture arrives at a lower resolution than the screen, NVIDIA RTX and Intel graphics upscale it with their own technology.
- **Virtual display.** The game can run at your screen's resolution and refresh rate, even if the host's is different.
- **Two-way audio.** You hear the game, and your microphone reaches the host as a virtual microphone.
- **Shared clipboard and files** between both devices.

## Unstable networks

Bridge;Gate is designed to keep the session smooth on uneven Wi-Fi, limited upload or mobile data:

<p align="center"><img src="docs/mala-red.png" alt="Four situations: lost packets are rebuilt, a lost frame resumes from the last good one, a full network lowers the bitrate, and a short pause does not lower the quality" width="100%"></p>

- **Error correction.** Every frame carries repair data that rebuilds lost packets.
- **Fast recovery.** With the NVIDIA encoder, after losing a frame the video continues from the last good one, without waiting for a full frame.
- **Congestion control.** Quality drops as soon as delay starts to build up, and recovers afterwards. Short pauses, common on mobile networks, do not lower it.
- **Shared upload.** If the host's connection cannot serve everyone, a guest relays the encrypted video to the others.

There are also three **experimental** techniques for very low bitrates: *skeleton*, *sharpness* and *still text*. The first is included but turned off; the other two are not yet part of the downloadable version.

The full explanation, with results and limitations, is in **[How it works](docs/how-it-works.md)**.

## Screens

| | |
|---|---|
| <img src="docs/img/menu.jpg" alt="Menu"> **Menu** · navigate with keyboard, mouse or controller. | <img src="docs/img/biblioteca.jpg" alt="Library"> **Library** · your games with covers and hours, those on your other PCs, and Steam and Epic. |
| <img src="docs/img/conectar.jpg" alt="Connect"> **Connect** · your PCs on the radar: online, off or ready to be turned on. | <img src="docs/img/sala.jpg" alt="Room"> **Room** · players, spectators, chat and connection status. |
| <img src="docs/img/perfil.jpg" alt="Profile"> **Profile** · level, rank, badges, favorites and activity. | <img src="docs/img/amigos.jpg" alt="Friends"> **Friends** · who is online and what they are playing; join their room. |
| <img src="docs/img/compartir.jpg" alt="Share"> **Share** · let your friends into your PC. | <img src="docs/img/accesos.jpg" alt="Access"> **Access** · what each person can do on your PC. |

<sub>Screenshots generated with sample data.</sub>

## Security and privacy

- **End-to-end encryption.** The server handles accounts, friends and invitations. If two devices cannot connect directly, it relays the data without being able to read it.
- **Only the game.** When you share a game, others cannot see or hear the rest of your PC, not even while it is opening. Sharing the desktop requires permission.
- **Verified guests.** Each guest's identity is checked and what they can send is limited. When you remove a device from your account, it loses access immediately.
- **Local log.** Technical information about each session is stored on your PC. It is only sent by authorized test devices, or by you if you attach it to a support request.
- **Signed updates.** They install automatically, never during a session.

## Documentation

| | |
|---|---|
| **[Downloads](https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest)** | Installers and steps for each platform. |
| **[How it works](docs/how-it-works.md)** | The path of a frame, how it handles a bad network, and the techniques being tested. |
| **[Troubleshooting](docs/troubleshooting.md)** | Connection, performance, picture, controllers, sound and remote power-on. |

## For developers

Bridge;Gate is written in Rust (2024 edition), with egui for the interface.

| Folder | Contents |
|---|---|
| `app/` | Windows and Mac application. |
| `crates/` | Protocol and server. |
| `servidor/` | Deployment with Docker. |
| `herramientas/` | Checks and development utilities. |

The Android and PS Vita clients are developed in the `android` and `vita` branches. Official builds are produced with GitHub Actions. Code comments and internal documents are in Spanish.
