# Test apps

A tiny real app, "Hello", in the shapes app files come in. `build.sh` makes
them from `src/` with the Android SDK; the results are kept here so that the
tests need no SDK.

    ANDROID_BUILD_TOOLS=~/Android/Sdk/build-tools/36.0.0 \
    ANDROID_PLATFORM=~/Android/Sdk/platforms/android-36 ./build.sh

`updates-1.pem` and `updates-2.pem` are keys that only the tests use, to sign lists
of updates. Teacake accepts them only when it is built for debugging.
