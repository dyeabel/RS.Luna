# Phone

[← Back to README](../README.md) · [Česky](cs/telefon.md)

You can also talk to Luna from an Android phone, at home on Wi‑Fi and, if you
[turn it on](#away-from-home), from anywhere. The app is only a remote control: Luna on the computer still does the understanding, deciding and doing, so the computer must be switched on.

## Pairing

1. At the computer say **“pair my phone”**, or in Luna's window on the Overview tab choose
   **Phone → Pair a phone…** A QR code appears on the screen. It works once and for five minutes.
2. The first time you turn it on, Windows asks whether Luna may access the network. Allow it for the
   type of network you are on at home.
3. Open the app on the phone and tap **Scan code**.

You remove a phone on the same tab. It loses access at once.

### The phone does not connect

- **The home network is “public” in Windows.** Windows blocks incoming connections on such a network. In
  *Settings → Network & internet* open your connection and choose **Private network**. Do this
  only at home.
- **You refused the firewall prompt.** Allow Luna in *Windows Security → Firewall & network protection
  → Allow an app through firewall*. On a managed computer only the administrator may be able to do this.
- **Guest Wi‑Fi** often separates devices from each other. Connect the phone to the main network.
- **The computer got a different address.** The app also tries its name. If that does not help, pair
  the phone again, or give the computer a fixed address in your router.

## Away from home

Unless you turn it on, nobody can reach Luna from elsewhere. There are two ways. Both work without a public IP
address and without changes in the router:

| | Without a VPN | With a VPN |
|---|---|---|
| **On the phone** | nothing extra | a VPN app |
| **Who can reach Luna** | the whole internet, but only a paired phone gets further | only your devices |
| **Good when** | the phone does not allow a VPN | you can have one, it is safer |

### Without a VPN: Tailscale Funnel

1. Install **Tailscale** on the computer and sign in with a private account. You do not need it on the phone.
2. In Luna's window on the Overview tab turn on **Phone → From the internet without a VPN**. The first time, an
   **Allow Funnel…** button appears, which opens your account's page. Allow it there.
3. Open the app on the phone once while still at home. It remembers the address, you do not pair again.

- **Tailscale cannot read the content.** It only passes on the encrypted connection. Luna holds the certificate and the phone
  trusts no other.
- **Pairing still works only at home.** From the internet Luna does not accept the code, even a correct one.
- **Anyone trying keys is blocked for a quarter of an hour after five attempts.** Luna disconnects anyone who does not show a key within 20
  seconds. Without a key she does not even reveal what she can do, and she keeps at most
  twelve connections from one network, so outside traffic cannot take up your place.
- **The way in exists only while Luna is running** and the switch is on. It disappears even after she crashes.
- The speed is enough for voice and photos, large files are sent more slowly than at home. Funnel is still
  in beta at Tailscale.

### With your own VPN

1. Set one up and sign both the computer and the phone in to it. **Tailscale** is the least work: it has an app
   for Windows and on Google Play, and nothing is set in the router. Luna also recognises WireGuard, ZeroTier
   and NetBird.
2. In Luna's window on the Overview tab turn on **Phone → Away from home too**. The address the phone will
   connect to appears under the switch.
3. Open the app on the phone once while still at home. It remembers the address, you do not pair again.
   At the bottom of its settings you then see the address it uses away from home.

- **The VPN must be running on both sides.**
- **A company VPN is not used.** Other people's devices are on it too.
- **A company-managed phone** may forbid your own VPN. Only the administrator can change that.
- **Not connecting although the VPN is running?** Windows may treat its network as public and block connections.
  Allow Luna in the firewall for the network type the VPN uses as well.

The computer must be on in both cases. The phone also refreshes reminders away from home, about
every quarter of an hour. It tries the home route and the internet route at almost the same time and takes whichever
answers first, so away from home it does not wait for the home one to fail.

## When the phone cannot reach the computer

- **The message is not lost.** It stays above the text box and the phone sends it once it reaches Luna,
  even if you close the app in the meantime. You find the answer in the conversation when you open it.
- **For a message older than ten minutes it asks first.** “mute the music” from the morning may no longer apply in the evening.
  Send it with the arrow, discard it with the cross.
- **It also asks when the connection broke halfway** and it is not certain that Luna got the message.
  This way nothing is done twice.
- At most twenty messages wait.

## What the phone can do

- Hold the button and speak, or type. The answer comes as text and in Luna's voice.
- Tap and [chat](#continuous-conversation) without tapping again.
- It understands the same commands as at the computer, and they are carried out on the computer.
- It does not show the [form](using-luna.md#form). When a sentence is missing something, Luna asks in a sentence.
- It reads a long answer sentence by sentence, so it starts talking at once and does not wait for the whole answer to be voiced.
- Send her a [photo, file, text or link](#photos-files-text-and-links).
- It can [open a link, an app or music on the phone](#opening-on-the-phone) and set an
  [alarm and timer](#alarm-and-timer-on-the-phone) on it.
- The button at the top left opens a menu with [earlier conversations](#earlier-conversations), the plan and settings.
- In **Plan** you can tick off tasks or add one, with a date too
  (“call the accountant by Friday”), mark today for habits and stop time tracking. In the two-week
  calendar you can add an event and tap it to edit or delete it, for a repeating one also just a single day.
  Projects are view only. The plan is visible only while connected to the computer.
- Above each answer it says **who handled it**: the local model on the computer, Claude, or
  “no model” for fixed commands. While working you also see this at the top next to the status.
- It announces reminders and timers even when the app is closed, the computer is off or you are away from home.

The answer is heard where the command came from. **Permission counts only where the question was asked:** “yes”
from the phone does not confirm what Luna asked about at the computer, and the other way round. For commands
the phone shows their exact wording.

### Earlier conversations

The menu at the top left shows the same conversations as the window on the computer, including the ones you had there.
It also searches what was said in them and shows the place. Tap a conversation to open it and
**continue** in it. Hold a row, or use the three dots in an open conversation, to pin it to the top,
rename or delete it. This changes it on the computer too. The pencil at the top right starts a new conversation.

Conversations stay on the computer, the phone only borrows them to read, so without a connection
they are not visible. What you say in incognito mode is not in the history.

### Moving between the computer and the phone

It is one conversation, it just moves elsewhere. Say **“continue on my phone”**, or on the phone
**“continue on the computer”**. The same is in the phone's menu (*Take over the conversation from the computer*, *Continue
on the computer*) and in the window under the three dots of a conversation.

- The answer Luna is just working out moves too, and so does long work, such as drawing.
- The phone learns about the move only if you have Luna open. Otherwise the conversation waits there, even if it
  stays [connected in the background](#connected-in-the-background).
- With several phones it moves to the one that is open, otherwise to the one used last.
- A permission question does not move. You have to give the command again.

### Pictures from Luna

“draw a hippo in winter” said into the phone arrives as a picture in the conversation. Tap it to enlarge it
(double tap or pinch to zoom in), save it to Pictures/Luna or send it on. On the computer
it stays in Downloads. On the phone it is there only until the app is next started, unless you save it.

While Luna is drawing or doing something long, there is a progress line above the microphone with a cross to stop it.
The phone sees only the work it asked for itself.

[Charts and diagrams](using-luna.md#charts-and-diagrams) also arrive on the phone as a picture.

### Screenshots

This is **off**. You turn it on only at the computer, in Settings on the **Phone** card with **Send
screenshots to the phone**. Then say into the phone:

- “send me screenshots”, “send me a screenshot” or “show me what's on the monitors”: every
  monitor arrives separately in full resolution, with a caption and the time.
- “send me the second screen”, “send me the left monitor”: only that one arrives.
- Right after that, “send it in more detail”: the same monitors arrive as left and right halves so that small
  text is readable. This works for ten minutes, only from the same phone and until you say something else.

A sentence about screenshots must not ask for anything more. “send me a screenshot and mute the sound” or “send Petr a
screenshot” does not send screenshots to the phone.

While the option is off or the app on the phone cannot show pictures, “show me what's on the monitors”
only describes the screens as before.

After “what's happening on my computer” Luna asks by herself whether she should send screenshots too.

A screenshot contains everything on the monitor, passwords and the terminal included. Only the phone that asked for it
gets it, it is not saved on the computer and the log keeps only their number. On the phone it stays until the app is
next started, unless you save it yourself. A locked computer is not captured. The sentence “take a
screenshot” still only saves a screenshot on the computer.

### Continuous conversation

Just **tap** the microphone and speak. Luna recognises the end of a sentence by two seconds of silence, answers and
listens again at once.

- **It ends** when you say “that's all”, “that's enough” or “enough”, stay silent for ten seconds, tap
  **End conversation** or leave the app.
- **Interrupt her** by tapping the microphone. Not by voice, the phone would hear her too.
- If you are already speaking, another tap sends the sentence at once without waiting for silence.
- You can turn it off in the app's settings. A tap then records one sentence until the next tap.

### Photos, files, text and links

Tap the **plus** next to the text box, or in another app choose **Share → Luna**. Nothing is sent
by itself: the attachment waits above the text box until you say, type or tap what to do with it.

| You send | And say, for example |
|---|---|
| a photo, at most 4 | *what's in the photo?*, *read what it says there* |
| PDF, Word, Excel, PowerPoint, LibreOffice, text | *summarize it*, *when do I have to pay it by?* |
| a link | *summarize it*, *open it on the computer* |
| text | *translate it*, *put it in the computer's clipboard*, *save it to my notes* |
| anything else | *save it to the computer* |

- You can keep asking for another ten minutes: “and what does the file say about the price?”, “what's on the left in that photo?”
- The **local model** reads them. When that is not enough, it asks whether it should show them to Claude. Claude gets
  them without a question only when you say “ask Claude…”.
- Files can have at most 20 MB in total. From a scanned PDF Luna sees the first four pages and says so.
  She may misread small print and names in photos.
- “save it” puts the file in Downloads. It does not overwrite an existing file and never runs a program. A photo is
  saved downscaled.
- The computer downloads the page behind a link. It cannot read what is only available after signing in.

### Opening on the phone

Say “on my phone” or “on my mobile” in the command:

- “open seznam.cz on my phone”, “search the web on my phone for a vánočka recipe”
- “play Queen on my phone on Spotify”, “next song on my phone”
- “open Maps on my phone”

If you turn on **Open links and music here** in the settings, you do not need to say “on my phone” for links and music,
and “on the computer” opens them on the computer. This works only from the phone and with the app open.
[In the background](#connected-in-the-background) a notification arrives instead, which you tap.
Whether a music app starts playing at once or only shows a search depends on the app. If you do not have it
on the phone, the service's website opens.

### Alarm and timer on the phone

They are set directly in the phone's Clock, so they ring even when Luna and the computer are off:

- “set an alarm on my phone for seven”, “wake me up on my phone at six thirty”
- “set an alarm on my phone for seven every weekday”
- “set a ten minute timer on my phone”, at most 24 hours

From the phone, “set an alarm for seven” is enough for an alarm. At the computer, without the words “on my phone” an alarm rings
on the computer, and with them it is set on the phone that currently has Luna open. A timer without them runs
in Luna even when asked from the phone.

- **The app must be open when setting it**, or [connected in the background](#connected-in-the-background).
  There the alarm is set once you tap the notification. Luna says the alarm is set only after the phone
  confirms it. If it does not answer within five seconds, she tells you to check it.
- **A one-off alarm works only for the next 24 hours.** For a later day Luna reminds you
  herself, like other reminders.
- **You have to cancel it in Clock**, Android does not let another app do it. “cancel the alarm on my phone” or
  “show alarms on my phone” opens their list. You cancel a timer there too.
- Luna has her own stopwatch, even if you ask for it from the phone.

### Talking with one tap

In the app's settings add a **button to the home screen** (a 1×1 circle with a microphone) or a **tile to Quick Settings**.
A tap opens Luna and starts a [conversation](#continuous-conversation) right away. A locked
phone has to be unlocked first.

### Connected in the background

In the app's settings turn on **Stay connected in the background**. It is off by default, because it
uses more battery. Luna then stays connected even when you do not have her open:

- **Answers and questions arrive as notifications.** Tapping only opens the app, nothing is read aloud.
  You answer a permission question only in the app.
- **A link, app, music, alarm and timer wait for a tap**, at most ten minutes. Android does not let
  an app in the background open anything. Stopping and starting playback works at once.
- **A change to reminders** made at the computer reaches the phone at once, not within a quarter of an hour.
- The status bar always shows a silent notification **Luna is connected** or **Looking for Luna**. The **Turn off**
  button turns the mode off.
- After a phone restart and after an update it connects by itself. If the system does not allow that, it tries
  once you open the app.
- When the computer does not answer, it tries less and less often, at most every five minutes, and at once when
  the network changes.
- After a long quiet period the phone puts the connection to sleep. If messages should arrive at once, find Luna under
  **Battery saving** and give her an exception.

### Reminders on the phone

Luna sends the phone the plan in advance and the phone then sets the alarm itself. It survives a restart too.

- At the first reminder the app asks for **notifications** and **Alarms & reminders**. Without the second
  permission they can be a few minutes late.
- What you enter from the phone it knows at once. A change made at the computer it learns when you open the app, otherwise
  at home on Wi‑Fi within about a quarter of an hour. So **a shorter timer set at the computer** may not make it
  with the app closed. [In the background](#connected-in-the-background) the phone learns everything at once.
- It knows repeating reminders a week ahead.
- With the app open Luna reads them aloud.
- **Snooze for 10 minutes** in the notification announces it again, even without a connection to the computer. A snoozed one rings
  only on the phone.
- If you cancel a reminder before it was due to ring again, its snoozed notification disappears from the phone
  with the new plan. A one-off that has already rung is not in the plan, so its snoozed notification
  always rings.

**“remind me when I get home to water the plants”** rings after you return, as soon as the phone
connects to the home network. “when I get home tomorrow” waits for tomorrow.

- **Luna does not read your location and does not send it anywhere.** The phone knows you are home because it reached
  the computer on its network. So the computer must be on.
- You must be away for at least five minutes, a Wi‑Fi dropout does not count. If you are at home right now, you get it only after
  your next return.
- Android may delay the notification by a few minutes.

## Settings on the phone

Open it from the menu at the top left. Changes apply at once and stay only on the phone.

- **App language:** same as the phone, Czech or English.
- **Appearance:** dark, light or same as the phone, four colours and the text size in the conversation.
- **Voice:** continuous conversation, reading answers aloud and speech rate. Several answers are read
  one after another. You silence them by starting to speak or sending something, or with the speaker at the top.
- **Reminders:** announcing with the app closed, the permissions needed and the next reminder.
- **Phone:** vibration, opening links and music on the phone, the [background connection](#connected-in-the-background)
  and a screen that stays on while Luna is open.
- **Computer:** deleting the conversation from the phone and disconnecting. What Luna remembers on the computer does
  not disappear with this.

## Security

- The connection is **off** until you turn it on or pair a phone.
- It accepts only addresses from the home network and, once **Away from home too** is on, from your own VPN. You can connect from the
  internet only if you turn on **From the internet without a VPN**.
- In the VPN the same applies as at home: encryption, certificate fingerprint and the phone's key.
- Everything is encrypted (TLS). The phone remembers the certificate fingerprint from the QR code, so no other
  device can pose as Luna.
- Each phone has its own key. The computer keeps only its fingerprint.
- A paired phone can do the same as you at the computer and can read earlier conversations too. If you lose it, remove it at once.
- Photos and files go only to the computer, the log keeps just a note such as “(+ fotku)” (a photo). Location and other data are
  removed from a photo beforehand. Luna does not follow instructions written inside attachments.
- A link may lead only to the internet, not into the home network. The phone opens only web addresses.
- In the background the app keeps the connection only if you turn that on, and it does not use the microphone. A lock
  screen that hides sensitive content shows only “Luna: new message” for messages. You cannot answer a question
  from it.
- The certificate and the list of phones are in the `data/telefon` folder.

## Installing the app

You [publish the app yourself](publishing-the-phone-app.md) through internal testing on Google Play. It does not
get into the public store.

## Settings on the computer

```toml
telefon = true
telefon_port = 47800
# Address of the network card Luna waits for the phone on. 0.0.0.0 means all of them
telefon_adresa = "0.0.0.0"
# Let the phone reach Luna through your own VPN too
telefon_mimo_domov = false
```
