# iPhone app

The iPhone app is the same Rust editor, wrapped in a tiny Objective-C shell (`Shell/main.m`)
that adds the system photo picker and Share sheet. You build it on a Mac with Xcode.

## One-time setup on the Mac

1. Install **Xcode** from the Mac App Store. Open it once, accept the licence, and let it install the iOS platform.
2. Open **Terminal** and install Homebrew (skip if you have it):
   ```sh
   /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
   ```
3. Install Rust and XcodeGen:
   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
   source "$HOME/.cargo/env"
   rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
   brew install xcodegen
   ```
4. Get the code and create the Xcode project:
   ```sh
   git clone https://github.com/robertwrayscode/rust-photo-editor.git
   cd rust-photo-editor/ios
   xcodegen
   open PhotoEditor.xcodeproj
   ```

## Run it on your iPhone

1. In Xcode, click **PhotoEditor** at the top of the left sidebar → **Signing & Capabilities**.
2. Tick **Automatically manage signing** and pick your **Team** (your Apple Developer account).
   If Xcode says the bundle identifier is taken, change `com.robertwray.rustphotoeditor` to something unique.
3. Plug your iPhone into the Mac and unlock it. On the iPhone, turn on
   **Settings → Privacy & Security → Developer Mode** (it restarts the phone).
4. Choose your iPhone in the device menu at the top of Xcode and press **▶ Run** (⌘R).
   The first build takes a few minutes because it compiles the Rust code.

## Send it to TestFlight (to install without the cable, or share with others)

1. Go to [App Store Connect](https://appstoreconnect.apple.com) → **Apps** → **+** → **New App**.
   Platform iOS, any name (e.g. "Rust Photo Editor"), and pick the same bundle identifier as in Xcode.
2. In Xcode choose **Any iOS Device (arm64)** as the destination, then **Product → Archive**.
3. When the Organizer window opens, click **Distribute App → App Store Connect → Upload** and accept the defaults.
4. After 10–30 minutes the build appears in App Store Connect under **TestFlight**.
   Add yourself (and anyone else) as a tester, then install the **TestFlight** app on the iPhone and accept the invite.

For each new version, raise **Build** (`CURRENT_PROJECT_VERSION` in `project.yml`, or in Xcode's General tab) before archiving.

## Notes

- `build-rust.sh` runs automatically before each Xcode build and compiles the Rust library for the device or simulator.
- After pulling new code, run `xcodegen` again if `project.yml` changed.
- The generated `PhotoEditor.xcodeproj` is not stored in git; `project.yml` is the source of truth.
