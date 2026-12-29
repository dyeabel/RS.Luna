[← Back to README](../README.md) · [Česky](cs/obrazovka-a-terminal.md)

# Screen, web and terminal

Luna can read the window you have in front, click in it, describe a picture and run a command in the terminal.

## Mouse, clicking and the web

Luna reads the whole window in front through the Windows interface for screen readers: text, links,
buttons and fields, and in a browser also the address, all tabs and the toolbar buttons. She takes first
what is visible right now, then the rest of the page. For pictures she has [sight](#looking-at-the-screen-and-pictures).
No browser extension is needed.

- **Tabs:** “what tabs do I have open”, “next tab”, “go to the third
  tab”, “switch to YouTube”, “close the Seznam tab”, “open a new tab”, “reopen
  the closed tab”. She switches without the mouse. She does not close the last tab, the whole browser would disappear.
- **One named step:** click something, scroll, go back a page, type text
  into a field or “type here…” where the cursor is, and read the page.
- **Keyboard shortcuts** in the window in front. They are pressed at once; “undo it in the window” reverts the change:

  | You say | Presses |
  |---|---|
  | “save it”, “save the file” | Ctrl+S |
  | “copy”, “copy that” | Ctrl+C |
  | “paste it”, “paste it here” | Ctrl+V |
  | “cut it” | Ctrl+X |
  | “select all”, “select everything” | Ctrl+A |
  | “find in the window”, “find on the page” | Ctrl+F |
  | “undo it in the window” | Ctrl+Z; a bare “undo that” undoes what Luna did |

- **Another shortcut:** “press control shift S”, “press F5”, “press Windows E”. Luna asks about
  each. She does not press Delete on its own, and Windows does not allow programs to press Ctrl+Alt+Delete.
- **A shortcut after another command:** you can say “open Chrome and paste it” or “select all and copy it”
  in one go. Not after closing or minimising a window, it would not be clear where to paste. “save it” while
  closing an app answers that app's question.
- **Right button:** “right click Nový soubor”, a bare “right click” where your mouse is.
- **Dragging:** “drag Obrázek to Koš” within one window, both ends must be visible. She asks every
  time. If you touch the mouse during it, she cancels it, even if you have handing over control turned off. She cannot
  drag between windows.
- **Working in a window in your own words:** “switch to the tab with the mail”, “find a
  desk in this shop”, “click the second result”, “how much is that chair on the page”. The local
  model picks the steps, at most seven in a row, and the window's content does not leave the computer.
- **You need not know the button's name.** “click the pencil”, “click the bin” or “click zoom out
  the map” is enough: programs name their icons for screen readers and the local model picks the one
  that does what you want. In seven web apps it found 140 of 148 places this way. In a program that
  does not name its icons it searches by picture and hits only about six in ten.
- **With Claude:** “summarize this page” and everything the local model cannot manage. Claude
  proceeds in at most 25 steps. Any sentence stops it.
- **When you touch the mouse or keyboard**, Luna immediately stops clicking and typing in the window and tells
  you. A bump against the desk does not count, and while a permission question is open you can do as you like.
  You can turn this off in Luna's window under What Luna may do. Tried with a mouse, not with a touchpad.
- **Permission** is needed for buying, sending, deleting and for text you did not say.
- **Maps and canvases** (Figma) are not described to screen readers. “click the yellow triangle” is found there on a
  screenshot by a [small local model](installation.md#models-for-documents-scans-and-images): Luna moves
  the mouse to the place, asks “Should I click here, where the mouse is pointing?” and clicks only after “yes”. It takes 6 to 9 s and the screenshot
  does not leave the computer. What is written in the window exactly as you say it (“click Undo History”)
  is found at once, without a model. If she does not find it, she asks whether she may show the window to Claude.
- **Several steps on a canvas** (“click the blue square and then the green one”) are also handled by the local model.
  She asks about each click separately.
- **After a click by screenshot** Luna checks whether anything changed in the window, and if not, she says so.
- **In games** only Claude clicks by screenshot.
- **Cannot:** windows run as administrator.

## Numbers on elements

When you do not know what a button is called, say “show numbers”.
Every clickable element of the window in front gets a label with a number.

| You say | What happens |
|---|---|
| “seven”, “number seven”, “click seven” | clicks element number 7 |
| “right click seven” | right-clicks it |
| “drag three to seven” | drags element 3 onto element 7, asking first |
| “drag three to Koš”, “drag Obrázek to number seven” | one end by number, the other by name |
| “hide the numbers” | the labels disappear |

- **The labels disappear** after you choose, after any other sentence (which is carried out as usual), after switching
  to another window and by themselves after 15 s. Until then Luna listens even without being addressed. If you say a number
  that is not there, she says so and keeps the labels.
- **While you are dictating**, a number chooses only while the labels are visible. Then it is typed again.
- **Permission applies the same** as for clicking by name. She asks about sending, a number by itself does not say
  what you are clicking.
- **No number is given to** text, pictures, sliders, elements that are not visible or are disabled, password
  and payment card fields, or a password manager. There are at most 99 labels.
- **She does not show them** in a terminal, in a password manager, in a game with a profile or on a command from the phone.
- “open Chrome and show numbers” does not work in one go, the window is still loading. “mute the sound and show numbers” does.

## Looking at the screen and pictures

- **“what do you see?”**, “what is this error?”, “how much does it cost on this page?” captures the window
  in front, “what's on my screen” the whole monitor. The screenshot is not saved anywhere.
- **“look in the browser at the Seznam page”** switches to the browser, finds the open tab and
  describes it. If it is not open, Claude opens it. “look in Discord” works the same way.
- When Luna's window or the console she runs in is in front, she looks at what is under it. She never clicks
  or types into her own window.
- **“what's in this picture?”** takes the picture from the clipboard (Win+Shift+S), “what's in the photo
  dovolená” finds it on disk by name.
- **The local model describes.** For a window the text is enough. For pictures it needs the setting
  `mistni_model_obraz`, a `mmproj-….gguf` file that belongs to its model. If it cannot manage,
  Luna asks whether she may show the picture to Claude. She does not give Claude files from disk.
- **Claude can click by screenshot.** The program checks for itself what is at that place,
  and if the window does not reveal it, asks the first time.
- With your permission Claude sees the whole window. In a browser also the address and the names of all tabs, and
  the question warns you about that. Sign-in keys are left out of the address. It does not get a screenshot when another
  window lies over it, or a payment card or other private data is filled in.
- Luna does not open a password manager or a wallet in the browser toolbar.

## Terminal

- **“run git status in the terminal”** types the command into the terminal you have in front.
  If there is none, she opens her own PowerShell window in your home folder.
- **“run the project tests in the terminal”** is not a literal command, Claude prepares it.
- **“what's in the terminal?”**, “what's that error in the terminal?” is explained by the local model.
- **Every command waits for permission.** You hear what will happen and where. A command from Claude is
  shown in full in a Windows notification. Anything that can change something waits for the words “I agree”.
- Permission applies to one command and one window. Enter comes only when exactly the approved command stands on an
  empty line, so it never goes into a password prompt or after text you have half typed.
- Claude sees only the output of its own command, the rest of the window only after further permission. Keys and passwords
  that can be recognised are blacked out.
- Nothing is ever typed into the window Luna herself runs in.
- You turn it off in Luna's window or with `terminal` in the settings.
- **Cannot:** a terminal run as administrator, full-screen programs (vim) and prompts that
  do not end with a character such as `>`, `$`, `#` or `❯`.
