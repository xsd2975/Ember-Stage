@echo off
rem Called under setlocal by dev.cmd and host.cmd.
if exist build.local.cmd call build.local.cmd
if not defined EMBER_BUILD_DIR set "EMBER_BUILD_DIR=%TEMP%\EmberStage-build"
if not defined JUCE_ROOT set "JUCE_ROOT=%CD%\..\..\JUCE"
for %%d in ("%EMBER_BUILD_DIR%") do set "EMBER_BUILD_DIR=%%~fd"
for %%d in ("%JUCE_ROOT%") do set "JUCE_ROOT=%%~fd"
if "%~1"=="--paths" exit /b 0
if exist "..\..\.cargo-local\bin\cargo.exe" if exist "..\..\.rust-local\toolchains" (
    set "CARGO_HOME=%CD%\..\..\.cargo-local"
    set "RUSTUP_HOME=%CD%\..\..\.rust-local"
    set "PATH=%CD%\..\..\.cargo-local\bin;%PATH%"
)
if defined VSINSTALLDIR goto cmake
set "finder=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer"
if exist "%finder%\vswhere.exe" (
    pushd "%finder%"
    for /f "tokens=*" %%d in ('vswhere.exe -latest -products * -version "[17.0,18.0)" -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath') do set "VSROOT=%%d"
    popd
)
if not exist "%VSROOT%\VC\Auxiliary\Build\vcvars64.bat" (
    echo Install Visual Studio 2022 with x64 C++ tools or use an x64 developer prompt. 1>&2
    exit /b 1
)
call "%VSROOT%\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
:cmake
set "CMAKE_BIN=%VSINSTALLDIR%Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
if exist "%CMAKE_BIN%\cmake.exe" set "PATH=%CMAKE_BIN%;%PATH%"
exit /b 0
