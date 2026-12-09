# FrameCulprit for Xbox Game Bar

A small UWP app whose only job is a Game Bar widget showing what FrameCulprit's overlay shows: FPS, 1% and 0.1% lows,
CPU and GPU temperature, RAM, ping and the latest alert. Game Bar draws widgets over
**exclusive fullscreen** games too, where FrameCulprit's own overlay window can't appear, and neither touches the game.

## How it gets its numbers

The widget is sandboxed and has **no capabilities**: no network, no file access outside its own folders. FrameCulprit
writes `frameculprit.json` into the widget's `LocalState` folder
(`%LOCALAPPDATA%\Packages\<widget family name>\LocalState`) once a second while a game runs, and every 5 seconds
otherwise, by writing a temporary file and renaming it over the old one. The widget reads it twice a second. If the
file is missing or more than 6 seconds old, the widget says FrameCulprit isn't running.

The format is `WidgetFeed` in `src-tauri/crates/core/src/widget.rs` (version 1). Values arrive pre-formatted in
the user's temperature unit, so the widget only displays text. FrameCulprit finds the widget by package name
(`FrameCulprit.GameBarWidget` locally, or the Store-assigned name ending in `.FrameCulpritGameBarWidget`) and writes
nothing when it isn't installed.

## Build

Needs Visual Studio 2022 with the **Universal Windows Platform development** workload and the Windows 11 SDK
(10.0.22621).

```powershell
$msbuild = "C:\Program Files\Microsoft Visual Studio\2022\Community\MSBuild\Current\Bin\MSBuild.exe"

# Development build (x64), packaged for local install:
& $msbuild FrameCulpritWidget.csproj -restore -p:Configuration=Debug -p:Platform=x64

# Microsoft Store upload (x64 + ARM64 bundle, .NET Native):
& $msbuild FrameCulpritWidget.csproj -restore -p:Configuration=Release -p:Platform=x64 "-p:AppxBundlePlatforms=x64|arm64" -p:AppxBundle=Always -p:UapAppxPackageBuildMode=StoreUpload
# -> AppPackages\FrameCulpritWidget_<version>_x64_arm64_bundle.msixupload
```

## Try it on your PC

Windows only installs signed packages, except in **Developer Mode** (Settings → System → For developers), where an
unpacked build can be registered for your account:

```powershell
$dir = "AppPackages\FrameCulpritWidget_1.0.0.0_x64_Debug_Test\Dependencies\x64"
Get-ChildItem "$dir\*.appx" | ForEach-Object { Add-AppxPackage -Path $_.FullName }   # framework packages, once
Add-AppxPackage -Register bin\x64\Debug\AppxManifest.xml
```

Start FrameCulprit and a game, press **Win+G**, open the **Widget** menu and choose **FrameCulprit**. Pin it (the pin
icon) to keep it on screen when Game Bar closes. To remove it: `Get-AppxPackage FrameCulprit.GameBarWidget |
Remove-AppxPackage`. A registered development build runs from `bin\x64\Debug`, so deleting that folder breaks it.

## Publish to the Microsoft Store

Players can't install it any other way without trusting a certificate, so the Store is the distribution channel; it
also signs the package for free.

1. Create a Microsoft Partner Center **individual developer account** (free) at
   <https://storedeveloper.microsoft.com>.
2. **Apps and games → New product → MSIX or PWA app**, reserve the name *FrameCulprit for Xbox Game Bar*.
3. In **Product management → Product identity**, copy *Package/Identity/Name* and *Publisher* into
   `Package.appxmanifest` (`<Identity Name=… Publisher=…>`) and *PublisherDisplayName*. The name should end in
   `.FrameCulpritGameBarWidget` so FrameCulprit recognises it (see `PACKAGE_NAMES` in `widget.rs`; add it there if not).
4. Build the Store upload (above) and submit the `.msixupload`. Category: *Utilities & tools*; mention that it needs
   the free FrameCulprit app from the website. Certification usually takes a few days.
5. Put the Store link in the FrameCulprit app's overlay settings and on the website.

## Licences

- App activation and the manifest's proxy-stub list come from Microsoft's
  [XboxGameBarSamples](https://github.com/microsoft/XboxGameBarSamples) (MIT).
- The **Xbox Game Bar SDK** NuGet package (`Microsoft.Gaming.XboxGameBar`) is under the *Microsoft Software License
  Terms for the Microsoft Game Bar SDK*: its listed distributables may ship inside an app that adds real
  functionality, provided end users agree to terms that protect Microsoft, which the Microsoft Store's standard
  application licence does. That's one more reason to distribute only through the Store.
- `Microsoft.NETCore.UniversalWindowsPlatform` is MIT.
