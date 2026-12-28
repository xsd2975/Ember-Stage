// Inside Face. Extern channel numbers are global (MIDI menu), destinations,
// controller selection and transmission options are edits to this Program.
void setExternMode(bool enabled) {
    resetSynthUI();
    const int ui = synUI();
    if (enabled) {
        remember();
        activateLayer(ui);
        rememberLayer(p.scene.load());
        p.layers[p.scene.load()].fetch_or(1 << ui);
    }
    writeField(synPerf() + 80, 1, enabled);
    int ch = p.externChannels[synLayer].load();
    flash("SYNTH " + String::charToString('A' + synLayer),
          enabled ? "EXTERN" : synP(0) ? "ANALOG" : "SAMPLES",
          !enabled ? String() : ch ? "MIDI Ch " + String(ch) : String("Channel off"));
}
void externMenu() {
    PopupMenu menu;
    menu.addSectionHeader("Extern   /   Saved with this Program");
    menu.addItem(1, "Echo Global to Extern", true, edit.ext.echo);
    const char *curves[] = {"Soft", "Mid", "Hard"};
    const char *devices[] = {"Modulation wheel", "Aftertouch", "Control pedal", "Swell pedal", "Volume pedal"};
    for (int i = 0; i < 3; ++i) {
        const int offset = 4096 * (1 + i);
        const int ch = p.externChannels[i].load();
        const int base = Piano::extBase(i);
        const auto &l = edit.ext.layers[i];
        PopupMenu layer, velocity, send;
        layer.addItem(offset, "Extern mode", true, editRead(base + 80, 1) != 0);
        for (int j = 0; j < 3; ++j)
            velocity.addItem(offset + 256 + j, curves[j], true, l.velocity == j);
        layer.addSubMenu("Velocity    /    " + String(curves[l.velocity]), velocity);
        auto numbers = [&](int field, String name, int current, int limit, bool off) {
            PopupMenu select;
            const int first = offset + field * 256;
            if (off)
                select.addItem(first + 128, "Off", true, current < 0);
            for (int start = 0; start < limit; start += 16) {
                PopupMenu group;
                const int end = jmin(start + 16, limit);
                for (int j = start; j < end; ++j)
                    group.addItem(first + j, String(j), true, current == j);
                select.addSubMenu(String(start) + " - " + String(end - 1), group, true, nullptr,
                                  current >= start && current < end);
            }
            layer.addSubMenu(name + "    /    " + (current < 0 ? String("Off") : String(current)), select);
        };
        numbers(2, "Bank MSB", l.msb, 128, true);
        numbers(3, "Bank LSB", l.lsb, 128, true);
        numbers(4, "Program change", editRead(base + 111, 7), 128, false);
        numbers(5, "CC number 1", l.cc[0], 120, false);
        numbers(6, "CC number 2", l.cc[1], 120, false);
        for (int j = 0; j < 5; ++j)
            send.addItem(offset + 7 * 256 + j, devices[j], true, (l.devices & (1 << j)) != 0);
        send.addItem(offset + 7 * 256 + 5, "Pitch stick", true, editRead(base + 58, 1) != 0);
        send.addItem(offset + 7 * 256 + 6, "Sustain pedal", true, editRead(base + 63, 1) != 0);
        layer.addSubMenu("Devices", send);
        layer.addItem(offset + 8 * 256, "Send on load", true, l.sendOnLoad);
        if (ch && ch == (p.globalChannel == 17 ? 1 : p.globalChannel.load()))
            layer.addSectionHeader("Shared Global channel   /   Echo blocked");
        menu.addSubMenu("Extern " + String::charToString('A' + i) +
                            (ch ? "    /    Ch " + String(ch) : String("    /    Off")),
                        layer);
    }
    panelMenu(menu, [this](int id) {
        remember();
        if (id == 1) {
            edit.ext.echo = !edit.ext.echo;
            return flash("EXTERN", "Echo Global", synSwitch(edit.ext.echo));
        }
        editExtern(id / 4096 - 1, (id / 256) % 16, id % 256);
    });
}
void editExtern(int i, int field, int value) {
    focusLayer(Piano::extUI(i));
    auto &l = edit.ext.layers[i];
    switch (field) {
    case 0: return setExternMode(!synP(80));
    case 1: l.velocity = value; break;
    case 2: l.msb = value == 128 ? -1 : value; break;
    case 3: l.lsb = value == 128 ? -1 : value; break;
    case 4: writeField(synPerf() + 111, 7, value); break;
    case 5:
    case 6: l.cc[field - 5] = value; break;
    case 7:
        if (value < 5)
            l.devices ^= 1 << value;
        else {
            const int bit = value == 5 ? 58 : 63;
            writeField(synPerf() + bit, 1, !synP(bit));
        }
        break;
    case 8: l.sendOnLoad = !l.sendOnLoad; break;
    }
    resetSynthUI();
    flash("EXTERN " + String::charToString('A' + i), "Program updated", "Shift + 8 for settings");
}
