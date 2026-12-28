// Face, manual p. 57. Page buttons and the Program dial edit global
// settings. No Program edit, undo snapshot or DSP rebuild is required.
int systemPage = 0;
bool systemConfirm = false, systemModel = false, systemBanks = false;
void systemMenu() {
    exitProgramUI();
    systemBanks = refreshBanks();
    programDial = ProgramDial::system;
    systemPage = 0;
    systemConfirm = systemModel = false;
    flashTop.clear();
    // A user opening Settings while scrolled to Effects must see the OLED.
    if (view && (panelLeft() > 2630.f || panelLeft() + span < 3260.f))
        p.scroll = 3600;
    repaint();
}
void resetGlobalSettings(bool banksAvailable) {
    if (banksAvailable && !memoryProtect)
        setMemoryProtect(true);
    p.globalTranspose = 0;
    p.fineTune = 0;
    p.dimLeds = false;
    p.resetSound();
    p.restoreMidi(XmlElement("Ember"));
    p.pedals.restore(XmlElement("Ember"));
    p.output.restore(XmlElement("Ember"));
    if (banksAvailable && memoryProtect)
        flash("SYSTEM", "Settings reset", "Program retained");
}
void systemAction(int id, int delta) {
    flashTop.clear();
    if (id == 142 || id == 143) {
        systemPage = jlimit(0, 5, systemPage + (id == 142 ? -1 : 1));
        systemConfirm = false;
        return;
    }
    if (systemPage == 4) {
        if (systemConfirm && id == 148) {
            systemConfirm = false;
            resetGlobalSettings(systemBanks);
        } else if (id == 149)
            systemConfirm = !systemConfirm;
        return;
    }
    if (id != 141 || !delta)
        return;
    switch (systemPage) {
    case 0:
        if (systemBanks && memoryProtect != (delta > 0))
            setMemoryProtect(delta > 0);
        break;
    case 1: p.globalTranspose = jlimit(-6, 6, p.globalTranspose.load() + delta); break;
    case 2: p.fineTune = jlimit(-50, 50, p.fineTune.load() + delta); break;
    case 3: p.dimLeds = delta < 0; break;
    case 5: systemModel = delta > 0; break;
    }
}
void paintSystem(Graphics &g) {
    const char *names[] = {"Memory Protect", "Global Transpose", "Fine Tune",
                           "LED Intensity", "Reset Settings", "Version / Model"};
    auto signedValue = [](int n) { return (n > 0 ? "+" : "") + String(n); };
    String title = String(systemPage + 1) + "/6  " + names[systemPage];
    String value, hint = "Page   Dial   Shift exit";
    switch (systemPage) {
    case 0: value = !systemBanks ? "Bank error" : memoryProtect ? "On" : "Off"; break;
    case 1: value = signedValue(p.globalTranspose.load()) + " st"; break;
    case 2: value = signedValue(p.fineTune.load()) + " cents"; break;
    case 3: value = p.dimLeds ? "Low" : "High"; break;
    case 4:
        value = systemConfirm ? "Are you sure?" : "Global only";
        hint = systemConfirm ? "3 Yes       4 Cancel" : "4 Reset";
        break;
    case 5: value = systemModel ? "Stage 88" : String("Ember ") + JucePlugin_VersionString; break;
    }
    displayOLED(g, false, title, value, hint);
}
