# Publishing the phone app

[← Back to README](../README.md) · [Česky](cs/vydani-telefonu.md)

The app gets onto a phone through **internal testing** on Google Play. It is not public:
only people whose e‑mail you add can install it, at most a hundred. You do not have to finish
the whole store setup for it, and the rule of twelve testers does not apply to it.

## What you need

Java JDK 17 or newer, Gradle 9.6 or newer and the Android SDK with the packages
`platforms;android-37.0` and `build-tools;36.0.0`. The script looks for the SDK in `ANDROID_HOME`, otherwise by
the line `sdk.dir=…` in the file `android/local.properties`. It installs nothing into the SDK. Gradle downloads
the app's libraries itself the first time.

You can build and check without signing like this:

```powershell
pwsh -File android/podepis.ps1 -BezPodpisu
```

`android/zkouska/zkouska.py` then goes through the app in a running emulator. The QR code reader does not work
in it, because Play Store, which is not there, downloads it.

## The first time

1. **Sign.** In the repository root run:

   ```powershell
   pwsh -File android/podepis.ps1
   ```

   It builds the app on your computer, creates your signing key in the folder
   `.jarvis-podpis` in your profile and saves `luna.aab` to Downloads. You make up the password
   and enter it only once. Windows stores it encrypted next to the key and only your account
   on this computer can read it, so note it down elsewhere too. The script asks again
   with the `-NoveHeslo` option. Do not put the key or the password into the repository.

2. **Create the app** in [Play Console](https://play.google.com/console): *Create app*,
   a name such as “Luna at home”, language English, app, free.
3. **Internal testing:** *Test and release → Testing → Internal testing → Create new
   release*. Leave signing to Google and upload `luna.aab`.
4. **Testers:** on the same page, on the *Testers* tab, create a list and add the e‑mail of the Google
   account you use in Play Store **on the phone**.
5. **The tester link:** open it on the phone, accept the invitation and install. The first time it may
   take several hours.

Think about the package name `io.github.dyeabel.jarvis`
([build.gradle.kts](../android/app/build.gradle.kts)) before the first upload. It cannot be changed later.

## Foreground service

The app has a service of type `connectedDevice` (permission `FOREGROUND_SERVICE_CONNECTED_DEVICE`). Play
Console asks about it in *App content → Foreground service permissions*. Explanation to paste:

> The app is a remote control for the Luna program on the user's computer. The service keeps an encrypted network connection
> to this paired computer so that answers, questions and reminders arrive as notifications even when
> the app is not open. The user turns it on with the “Stay connected in the background” switch, which is
> off by default. A permanent notification with a “Turn off” button is visible the whole time. The service does not use
> the microphone or location.

Google also wants a short video for this: turning the switch on, leaving the app and an answer arriving as a notification.

## Further versions

Run `podepis.ps1` again and upload the new file. The version number is the number of commits, so it grows by itself
after every saved change.

## What you may want to ask your administrator

- If your company allows only selected apps on the phone, the internal test may not install.
  Google's documentation does not address this explicitly. The administrator must allow the app, or make it
  available to the organisation (*Advanced settings → Managed Google Play*).
- If the phone has a work and a personal profile, try the personal one.

## Privacy

Google wants a link to a privacy policy for apps. If Play Console requires it for internal testing
too, publish this text somewhere with a public link:

> The Luna app is a remote control for the Luna program on your computer. Text, audio that you record
> by holding the button or in a conversation that you start with a tap, and photos or files that you add to it yourself are sent encrypted only to
> the computer you paired it with. It sends nothing to the author
> or anyone else, and contains no ads or analytics. The phone stores
> the computer's address, the access key, the settings and the scheduled reminders and those announced in the last day. Pictures that Luna
> drew for you are kept until the app is next started; they reach the gallery only if you save them. You delete the connection and reminders
> with Disconnect, everything by uninstalling. What the computer
> passes on further is determined by Luna's settings on it.
