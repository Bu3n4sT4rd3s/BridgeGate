# Troubleshooting

Before you start, **update Bridge;Gate on both devices** and run *Settings › Check that everything works*. This checks capture, encoder, sound, controllers, firewall and connection.

[← Back to the main page](../README.md) · [Español](es/problemas.md)

**Contents:** [Connection](#connection) · [Performance](#performance) · [Picture](#picture) · [Controllers](#controllers) · [Games and emulators](#games-and-emulators) · [Sound](#sound) · [Remote power-on](#remote-power-on) · [Installation](#installation) · [Support](#support)

## Connection

| Problem | Solution |
|---|---|
| **The other PC does not appear** | Sign in with the same account on both devices and check that Bridge;Gate is open on the host. It may be minimized next to the clock. |
| **It appears but does not connect** | Accept the Windows firewall prompt. Some company, hotel or campus networks block UDP traffic: try another one. |
| **It disconnects after a while** | Check the Windows power options so the host does not go to sleep. |

## Performance

Show the statistics with `Ctrl+Shift+I`:

- **High loss or delay:** the cause is the network.
  - Connect the host by cable. This is the most effective measure.
  - On Wi-Fi, use the 5 GHz band and move closer to the router.
  - Lower the quality in the PC's page. A stable picture at 30 fps is usually more comfortable than an uneven one at 60.
  - On mobile data, short pauses are common and depend on the network.
- **Normal loss and delay:** check whether the game runs smoothly on the host itself, and update the graphics drivers. On NVIDIA cards, the custom encoder requires version 522 or later.

## Picture

| Problem | Solution |
|---|---|
| **The desktop is not shown** | The host may not have given you that permission. Open a game from the list. |
| **Nothing is shown while the game opens** | This is intended: it avoids showing the rest of the PC. |
| **The picture stays black** | Windows does not allow administrator prompts or the lock screen to be captured. Accept them or unlock the host. Some applications also block capture. |
| **Capture fails on a laptop with two graphics cards** | In the Windows graphics settings, change which card the game uses, or connect the display to the other one. |

## Controllers

| Problem | Solution |
|---|---|
| **The game does not detect any controller** | The host needs ViGEmBus. Bridge;Gate installs it when it receives the first controller: accept the prompt. It is also included in the zip download. |
| **Controllers are missing or change order in a Steam game** | This is usually caused by Steam Input. In Steam, open the game's *Properties › Controller*, turn it off and restart the game. |
| **Two characters respond to the same player** | In the room, check the assigned seats and who has the keyboard. |

## Games and emulators

| Problem | Solution |
|---|---|
| **A game does not appear** | In the *Library*, press *+ Add game* and pick its `.exe`. If it comes from a store such as Steam or Epic, open the store at least once. |
| **It opens with a different emulator** | Choose the emulator in the game's settings. |

## Sound

| Problem | Solution |
|---|---|
| **The game cannot be heard** | Sound is only sent while a game is open. If it already is, turn off *Mute my speakers* on the host (*Settings › Share*). |
| **The microphone cannot be heard** | It is off when you start. Turn it on with `Ctrl+Alt+Shift+N` or from the room menu. |

## Remote power-on

It depends on each PC's hardware. Bridge;Gate analyzes the PC and tells you what still needs setting up.

- **Connection:** use a cable. Most PCs cannot be turned on over Wi-Fi once they are off.
- **BIOS:** enable power-on over the network (*Wake on LAN* or *Power On By PCI-E*) and disable *ErP*.
- **Windows:** allow the network card to wake the computer.

## Installation

Windows may show the "Windows protected your PC" notice because the application is not yet widely known. Download it only from the [official page](https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest) and click *More info › Run anyway*.

## Support

If the problem persists, open a ticket in *Settings › Advanced › My tickets*. Say what you were doing, the approximate time and the version on each device, and attach the diagnostics.
