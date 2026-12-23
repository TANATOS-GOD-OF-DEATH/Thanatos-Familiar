# Oleg's animation and behavior

This document describes Oleg's currently implemented animation and behavior system. The v0.1.4 panel and artwork changes do not replace or redefine these character animations. It does not specify a future character-pack API.

## Visual foundation

Oleg is a levitating, hooded little reaper with a scythe and small ears. The ordinary anatomy does not include visible legs. Movement and expression use the head, eyes, arms, cloak, scythe and headphones. The procedural sprite has a 32 × 36 source grid. Ordinary widths are 64, 96, 128, 192 and 256 logical pixels, with integer pixel scaling. Configurable animation rates are 6, 12 and 24 FPS (12 by default).

The separate compact portrait uses a round transparent mask, at 24, 32, 48, 64, 96 or 128 logical pixels in v0.1.3. Launcher artwork is independent of the animated sprite and compact portrait.

## Core states

| State | Visual behavior and transitions |
| --- | --- |
| Idle | Levitation with subtle bobbing, cloak movement, periodic blinking and glances. Random decorative actions and transitions into Sitting occur while idle. |
| Sitting | Relaxed hovering, with a different lower-cloak pose. It is not a conventional legged sitting posture. Naturally alternates with Idle. |
| Sleeping | Eyes closed and cloak drawn around the body. The settling transition uses yawning and a changed pose rather than body compression. Once settled, the pose is static unless a reaction or wake event requires drawing. |
| Dragging | Held by the pointer; floating body and cloak react to movement. Facial expression can show irritation. After release it returns to the ordinary state and can adjust its cloak. |
| Dancing | A continuous base animation uses body, head, cloak and headphones, without legs. The selected playing MPRIS player can trigger dance behavior when enabled. Audio rhythm analysis optionally accents the dance. |

## Gesture overlays and expressions

| Gesture | Duration | Condition |
| --- | --- | --- |
| Pet | 1.5 s | Repeated pointer strokes over the hood without button presses. The sleeping reaction does not wake Oleg or reset the sleep deadline. |
| Cloak | 0.75 s | Short cloak adjustment after release from dragging. |
| Yawn | 1.8 s | Decorative action and sleep-related transition. |
| Hood | 1.2 s | Hood adjustment, including wake reactions. |
| Shake | 1.0 s | Rapid direction reversals during dragging, with a rate-limited complaint. |

Rapid repeated clicks cause accumulated irritation with recovery over time. Dragging does not count as repeated tapping. The shake detector uses three quick direction reversals with motion of at least 18 logical pixels per step, up to 180 ms between steps in a 750 ms window; the cooldown is 12 seconds. Long holds can trigger existing complaints.

Blinking, glances, cloak movement, sparks, petting and decorative gestures can be disabled. Gestures and chatter respect the existing settings. Important notifications and timer completion retain priority over decorative phrases and poses.

## Sleep and wake

The initial inactivity timeout defaults to 120 seconds, with selectable 30 s, 1, 2, 5 or 10 minutes, or never. Cyclic sleep uses a random sleep interval (default 5–15 minutes) and active interval (10–30 minutes); both ranges are configurable. Self-waking can be disabled for indefinite sleep.

A click or important event can wake a visible character. Critical application-notification wake behavior is configurable. Waking can include the hood adjustment gesture. A sleeping character's petting reaction remains asleep. Hidden and compact states do not spontaneously restore themselves when a sleep deadline ends.

## Dance and audio accents

The base frame sequence continues with rhythm-analysis disabled. Optional PipeWire analysis accents the existing dance using a bounded amplitude in the range 0–1. A repeated accent cannot occur sooner than 240 ms; the target decays over 480 ms, with smoothing based on elapsed time. Sensitivity changes the detection threshold and intensity changes movement strength.

The selected MPRIS player determines music behavior. Analysis is used only when needed, suspended when compact or fully hidden, and does not monitor the microphone.

## Wandering

The home point is the manually chosen position. Oleg can levitate on a small randomized walk with an eased path, remain on the configured output, pause and return home. The radius is 100, 250, 500 px or the entire monitor (default 250).

Movement modes are horizontal, limited levitation (vertical offset within ±30 logical px relative to the home point) and free flight. Manual dragging may cross outputs. Mouse interaction, open menus and important events interrupt wandering. Sleep, compact mode and full hiding suspend it. Edge snapping after manual dragging is optional.

## Rendering and presentation modes

Pose transitions interpolate small offsets and cloak shape rather than rescaling the head and torso. The renderer compares images and skips unchanged buffer submissions. A fully settled sleeping pose and a static compact icon do not need continuous drawing. Compact mode pauses sleep and movement; full hiding releases the desktop graphics connection. These modes are visibility and scheduling states rather than additional ordinary body sprites.

The context-menu reply is a separate presentation event, not an animation. In the approved v0.1.3 menu revision, hovering an appropriate row draws an existing character phrase once per entry.
