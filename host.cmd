@echo off
setlocal
cd /d "%~dp0"
if "%~1"=="--build-dir" goto paths
if "%~1"=="--juce-dir" goto jucepath
call environment.cmd || exit /b 1
set "OUT=%EMBER_BUILD_DIR%"
if defined EMBER_PACKAGE_DIR set "OUT=%EMBER_PACKAGE_DIR%"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%CD%\target"
if not exist "%JUCE_ROOT%\CMakeLists.txt" (
    echo Set JUCE_ROOT in build.local.cmd or put JUCE next to Ember. 1>&2
    exit /b 1
)
if not exist "%CARGO_TARGET_DIR%\release\ember.lib" (
    echo Run dev.cmd cargo build --release first. 1>&2
    exit /b 1
)
if not exist "%OUT%\target\release" mkdir "%OUT%\target\release" || exit /b 1
for %%f in (plugin.cpp smoke.cpp CMakeLists.txt stage.jpg caps.png shadows.png panel_strip.jpg panel_controls.png dial_frames.png dock_frames.png keybed.png settings_back.png dial_frames.h keybed.h program*.h midi*.h smoke*.h stage*.h) do (
    copy /y "%%f" "%OUT%\" >nul || exit /b 1
)
copy /y "%CARGO_TARGET_DIR%\release\ember.lib" "%OUT%\target\release\" >nul || exit /b 1
cd /d "%OUT%" || exit /b 1
rem Refresh translation units for MSBuild after changing indirect headers or Rust.
cmake -E touch_nocreate plugin.cpp smoke.cpp || exit /b 1
cmake -S . -B build -G "Visual Studio 17 2022" -A x64 "-DJUCE_ROOT=%JUCE_ROOT%" || exit /b 1
cmake --build build --config Release -j 4 --target %*
exit /b %errorlevel%
:paths
call environment.cmd --paths || exit /b 1
if defined EMBER_PACKAGE_DIR set "EMBER_BUILD_DIR=%EMBER_PACKAGE_DIR%"
echo(%EMBER_BUILD_DIR%
exit /b 0
:jucepath
call environment.cmd --paths || exit /b 1
echo(%JUCE_ROOT%
exit /b 0
