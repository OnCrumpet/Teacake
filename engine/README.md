# The engine

Teacake's engine has a repository of its own,
[OnCrumpet/Teacake-Engine](https://github.com/OnCrumpet/Teacake-Engine): a fork
of [APK Starter](https://github.com/Jimbambuli/apk-starter) and the parts that it
is made of, with their history and licenses. `build.py` here builds the commit
that it names, and the app tests (`tests/apps`) use this build.

To change the engine, commit to its repository and push that. Then put the new
commit into `COMMIT` in `build.py`, together with the app tests that show the
change. The engine alone is built by its own `build.py`.
