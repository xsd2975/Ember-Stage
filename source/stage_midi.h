// Inside Face. Menus use the same settings in the scaled and full panel.
void publishFocus() {
    if (generation == p.generation && p.remoteFocus.load() < 0) {
        auto &index = p.focusIndex[p.scene.load()];
        index[0] = orgLayer;
        index[1] = pnoLayer;
        index[2] = synLayer;
        p.midiFocus = Piano::encodeFocus({orgLayer, pnoLayer, synLayer, focused,
                                         sectionEdit, fxPianoGroup, fxSynthGroup});
    }
}
bool readMidiFocus() {
    const int value = p.remoteFocus.exchange(-1);
    if (value < 0)
        return false;
    auto f = Piano::decodeFocus(value);
    orgLayer = f.organ;
    pnoLayer = f.piano;
    synLayer = f.synth;
    focused = f.fx;
    sectionEdit = f.sectionEdit;
    fxPianoGroup = f.fxPianoGroup;
    fxSynthGroup = f.fxSynthGroup;
    if (p.solo >= 0)
        p.solo = focused;
    return true;
}
void auxMenu() {
    PopupMenu menu;
    menu.addSectionHeader("Aux KB   /   Program");
    menu.addItem(1, "Enable", true, edit.auxEnabled);
    for (int k : {3, 4, 0, 1, 2, 5, 6})
        menu.addItem(10 + k, partName[k], true, (edit.auxMask & (1 << k)) != 0);
    menu.addSeparator();
    menu.addSectionHeader("Velocity curve");
    int i = 0;
    for (auto name : {"Soft", "Medium", "Hard"}) {
        menu.addItem(20 + i, name, true, i == edit.auxCurve);
        ++i;
    }
    panelMenu(menu, [this](int id) {
        remember();
        if (id == 1)
            edit.auxEnabled = !edit.auxEnabled;
        else if (id >= 20)
            edit.auxCurve = (uint8)(id - 20);
        else
            edit.auxMask ^= 1 << (id - 10);
        flash("AUX KB", edit.auxEnabled ? "Enabled" : "Off",
              String(std::popcount(edit.auxMask)) + " layers  /  Ch " + String(p.auxChannel.load()));
    });
}
void midiMenu() {
    PopupMenu menu;
    menu.addSectionHeader("MIDI   /   Channels");
    auto channel = [](PopupMenu &m, int which, String name, int current) {
        PopupMenu sub;
        auto label = [](int i) { return i == 17 ? String("Omni") : i ? String(i) : String("Off"); };
        for (int j = 0; j <= (which == 0 ? 17 : 16); ++j)
            sub.addItem(100 + which * 20 + j, label(j), true, j == current);
        m.addSubMenu(name + "    " + label(current), sub);
    };
    channel(menu, 0, "Global", p.globalChannel);
    channel(menu, 1, "Aux KB", p.auxChannel);
    for (int sec = 0; sec < 3; ++sec) {
        PopupMenu sub;
        bool linked = p.sectionChannels.load() & (1 << sec);
        sub.addItem(10 + sec, "Section   /   Use A for all layers", true, linked);
        for (int layer : Piano::groupLayers[sec])
            if (layer >= 0 && (!linked || layer == Piano::groupLayers[sec][0]))
                channel(sub, 2 + layer, partName[layer], p.layerChannels[layer]);
        menu.addSubMenu(sec == 0 ? "Organ" : sec == 1 ? "Piano" : "Synth", sub);
    }
    PopupMenu ext;
    for (int i = 0; i < 3; ++i)
        channel(ext, 9 + i, "Extern " + String::charToString('A' + i), p.externChannels[i]);
    menu.addSubMenu("Extern", ext);
    menu.addSeparator();
    menu.addItem(1, "Local keyboard", true, p.localOn);
    menu.addItem(2, "CC + NRPN", true, p.useNrpn);
    menu.addItem(3, "Transpose MIDI at output", true, p.transposeOut);
    auto mode = [&](int base, String name, int current) {
        PopupMenu sub;
        const char *modes[] = {"Off", "Send", "Receive", "Send + Receive"};
        for (int j = 0; j < 4; ++j)
            sub.addItem(base + j, modes[j], true, j == current);
        menu.addSubMenu(name + "    " + modes[current], sub);
    };
    mode(20, "Controllers", p.ctrlMode);
    mode(30, "Devices", p.deviceMode);
    mode(40, "Program Change", p.pcMode);
    mode(50, "PC Ext / Preset Library", p.pcExtMode);
    panelMenu(menu, [this](int id) {
        if (id >= 100) {
            int i = (id - 100) / 20, ch = (id - 100) % 20;
            auto &target = i == 0 ? p.globalChannel : i == 1 ? p.auxChannel :
                           i < 9 ? p.layerChannels[i - 2] : p.externChannels[i - 9];
            target = ch;
        } else if (id >= 20)
            (id >= 50 ? p.pcExtMode : id >= 40 ? p.pcMode : id >= 30 ? p.deviceMode : p.ctrlMode) = id % 10;
        else if (id >= 10)
            p.sectionChannels.fetch_xor(1 << (id - 10));
        else if (id == 1)
            p.localOn = !p.localOn;
        else if (id == 2)
            p.useNrpn = !p.useNrpn;
        else if (id == 3)
            p.transposeOut = !p.transposeOut;
        flash("MIDI", p.globalChannel == 17 ? "Global Omni" : "Global " + String(p.globalChannel.load()),
              p.localOn ? "Local On" : "Local Off");
    });
}
