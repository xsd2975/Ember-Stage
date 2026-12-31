// Third toolbar view. The rear elevation is cropped from FullStage/Stage4_Rear.png.
// All positions are in the same 1200 x 620 design space as the playing views.
static constexpr int settingsView = Piano::settingsView;
enum SettingsTab { systemTab, soundTab, pedalsTab, midiTab, auxTab, externTab, outputTab, mappingTab, velocityTab };
static constexpr const char *tabNames[] = {"System", "Sound", "Pedals", "MIDI", "Aux KB", "Extern", "Output", "Mapping", "Velocity"};
int previousView = 0, settingsTab = systemTab, jack = 2, midiGroup = 0, extLayer = 0;
bool settingsReset = false, extDevices = false;
Point<float> settingsPointer{-1, -1};
Image settingsBackdrop = ImageCache::getFromMemory(BinaryData::settings_back_png, BinaryData::settings_back_pngSize);

void openSettings(int tab) {
    if (view != settingsView) {
        previousView = view;
        exitProgramUI();
        flashTop.clear();
        settingsPointer = {-1, -1};
    }
    view = p.view = settingsView;
    settingsTab = tab;
    settingsReset = false;
    if (tab == systemTab)
        refreshBanks();
    setWantsKeyboardFocus(true);
    if (isShowing())
        grabKeyboardFocus();
    repaint();
}

using SBox = Rectangle<float>;
static SBox settingsTabBox(int i) { return {28.f + i * 109, 176, 109, 48}; }
static SBox settingsPanic() { return {1026, 183, 138, 32}; }
static SBox managerButton() { return {1015, 236, 149, 28}; }
static SBox settingsDefaultButton() { return {425, 236, 149, 28}; }
bool hasDefaultButton() const { return settingsTab == systemTab || settingsTab == outputTab; }
static SBox settingsRow(int i) { return {36.f + (i / 7) * 590, 269.f + i % 7 * 45, 538, 36}; }
static SBox settingsControl(int i) { return settingsRow(i).withTrimmedLeft(298).reduced(0, 2); }
struct RearPort {
    float x, width;
    int tab, pedal;
    const char *name;
    SBox bounds() const { return {x, 106, width, 37}; }
};
static constexpr RearPort ports[] = {
    {654, 18, pedalsTab, 5, "Foot switch"}, {685, 16, pedalsTab, 4, "Rotor pedal"},
    {701, 40, midiTab, 0, "MIDI"}, {802, 19, pedalsTab, 3, "Triple pedal 2"},
    {821, 15, pedalsTab, 2, "Sustain pedal"}, {836, 14, pedalsTab, 1, "Organ swell"},
    {850, 15, pedalsTab, 0, "Control pedal"}, {865, 72, outputTab, 0, "Output routing"}};

struct Setting {
    enum Kind { text, step, toggle, action, select, meter } kind = text;
    String name, value;
    std::function<void(int)> change;
    int state = 0;
};
struct SettingsPage {
    String heading[2], hint;
    Setting rows[14];
};
// Build a fresh snapshot for either rendering or a single input event. No callbacks
// survive a program change. The OLED and the page share the same edit functions.
SettingsPage settingsPage() {
    SettingsPage page;
    auto &rows = page.rows;
    auto &titles = page.heading;
    auto &hint = page.hint;
    auto adjust = [&](int i, String name, String value, auto change) {
        rows[i] = {Setting::step, name, value, change};
    };
    auto toggle = [&](int i, String name, bool enabled, auto change) {
        rows[i] = {Setting::toggle, name, enabled ? "On" : "Off", change, enabled};
    };
    auto channel = [&](int i, String name, std::atomic<int> &param, int max = 16) {
        int v = param;
        adjust(i, name, v == 17 ? "Omni" : v ? String(v) : String("Off"),
               [&param, max](int d) { param = jlimit(0, max, param.load() + d); });
    };
    auto sign = [](int v) { return (v > 0 ? "+" : "") + String(v); };
    static constexpr const char *curves[] = {"Soft", "Medium", "Hard"};
    static constexpr const char *sections[] = {"Organ", "Piano", "Synth", "Extern"};
    const bool ready = p.programReady() && generation == p.generation;
    if (settingsTab == systemTab) {
        titles[0] = "Interface";
        titles[1] = "Library & storage";
        const bool atMax = getWidth() + 1 >= maxWindowWidth();
        adjust(0, "Window scale", String(roundToInt(getWidth() / 12.f)) + (atMax ? "%  MAX" : "%"),
               [this](int d) { stepWindowScale(d); });
        toggle(1, "Octave labels", p.octaveLabels, [this](int) { p.octaveLabels = !p.octaveLabels; });
        adjust(2, "LED intensity", p.dimLeds ? "Low" : "High", [this](int d) { p.dimLeds = d < 0; });
        rows[3] = {Setting::text, "Tuning"};
        adjust(4, "Global transpose", sign(p.globalTranspose) + " st", [this](int d) {
            p.globalTranspose = jlimit(-6, 6, p.globalTranspose.load() + d);
        });
        adjust(5, "Fine tune", sign(p.fineTune) + " cents", [this](int d) {
            p.fineTune = jlimit(-50, 50, p.fineTune.load() + d);
        });
        rows[6] = {Setting::text, "A4 reference", String(440. * std::exp2(p.fineTune.load() / 1200.), 2) + " Hz"};
        rows[7] = {Setting::action, "Sound library", "Set folder...", [this](int) {
            libraryView.open(Library::artists);
            libraryView.pickFolder();
        }};
        auto path = p.libraryPaths().root.getFullPathName();
        rows[8] = {Setting::text, {}, path.isEmpty() ? "No library selected" : path};
        if (bankEntries.empty())
            rows[9] = {Setting::text, "Memory protect", "Bank file unavailable"};
        else
            toggle(9, "Memory protect", memoryProtect, [this](int) { setMemoryProtect(!memoryProtect); });
        rows[10] = {Setting::text, "System"};
        rows[11] = {Setting::text, "Instrument", "Stage 88"};
        rows[12] = {Setting::text, "Ember Stage", String("v") + JucePlugin_VersionString};
        rows[13] = {Setting::action, "Global settings", settingsReset ? "Confirm reset" : "Reset settings...",
                    [this](int) {
                        if (!settingsReset)
                            settingsReset = true;
                        else {
                            settingsReset = false;
                            if (refreshBanks())
                                resetGlobalSettings(true);
                        }
                    }, settingsReset};
        hint = settingsReset ? "Reset tuning, LEDs, sound, pedals, MIDI and outputs. The Program is retained. Esc cancels."
                             : "Memory protect locks the user Program banks against writes.";
        if (!settingsReset && settingsDefaultButton().contains(settingsPointer))
            hint = "Use this size for new windows. Smaller screens and host limits still apply.";
    } else if (settingsTab == soundTab) {
        titles[0] = "Piano";
        titles[1] = "Rotary speaker";
        rows[3] = {Setting::text, "Organ"};
        auto soundRow = [&](int i, int k) {
            adjust(i, soundLabels[k], soundValue(k, p.sound[k]), [this, k](int d) {
                p.sound[k] = Piano::clampSound(k, p.sound[k].load() + d);
            });
        };
        soundRow(0, 0);
        soundRow(1, Piano::pedalLevel);
        soundRow(4, Piano::tonewheelMode);
        soundRow(5, Piano::clickLevel);
        for (int k = 2; k <= 6; ++k)
            soundRow(k + 5, k);
        hint = settingsRow(1).contains(settingsPointer)
                   ? "Pedal Noise: -24 to +18 dB. Enable Pedal Noise on the Piano layer to hear the pedal."
                   : "Sound settings apply across Programs. Control and swell assignments are under Pedals.";
    } else if (settingsTab == pedalsTab) {
        static constexpr const char *jacks[] = {"Control", "Organ swell", "Sustain", "Triple pedal 2", "Rotor", "Foot switch"};
        static constexpr int meters[] = {0, 1, 2, 3, 6, 7};
        static constexpr int cc[] = {11, 4, 64, 67, 66, 70, 65, 26, 27};
        static constexpr const char *fields[][4] = {
            {"Type", "Function", "Gain"}, {"Type", "Function", "Gain"},
            {"Type", "Right pedal", "Left pedal", "Middle pedal"}, {"Left pedal", "Middle pedal", "Right pedal"},
            {"Type", "Function"}, {"Type", "Switch A", "Switch B"}};
        titles[0] = "Pedal inputs";
        titles[1] = jacks[jack];
        for (int i = 0; i < 6; ++i)
            rows[i] = {Setting::select, jacks[i], i == 3 ? String("Triple") : pedalValue(pedalSetting(i, 0)),
                       [this, i](int) { jack = i; }, i == jack};
        for (int k = 0; k < 4; ++k) {
            int field = pedalSetting(jack, k);
            if (field >= 0)
                adjust(7 + k, fields[jack][k], pedalValue(field), [this, field](int d) { changePedal(field, d); });
        }
        const bool triple = jack == 2 && pedalSetting(2, 2) >= 0;
        int count = jack == 3 || triple ? 3 : jack == 5 && pedalSetting(5, 2) >= 0 ? 2 : 1;
        for (int k = 0; k < count; ++k) {
            int m = meters[jack] + k;
            int reading = p.pedals.meter[m];
            int raw = reading < 0 ? -1 : reading >> 8;
            String values = reading < 0 ? String("--   /   --") : String(raw) + "   /   " + String(reading & 127);
            rows[14 - count + k] = {Setting::meter, "MIDI CC " + String(cc[m]), values, {}, raw};
        }
        hint = "Pedal monitor    /    Incoming CC and adjusted value (0-127). The bar shows the incoming value.";
    } else if (settingsTab == midiTab) {
        titles[0] = "Channels";
        titles[1] = "MIDI behavior";
        channel(0, "Global", p.globalChannel, 17);
        channel(1, "Aux keyboard", p.auxChannel);
        adjust(2, "Section", sections[midiGroup], [this](int d) { midiGroup = jlimit(0, 3, midiGroup + d); });
        if (midiGroup < 3) {
            const int mask = 1 << midiGroup;
            bool linked = (p.sectionChannels & mask) != 0;
            toggle(3, "Use channel A for all layers", linked, [this, mask](int) { p.sectionChannels.fetch_xor(mask); });
            int i = 4;
            for (int k : Piano::groupLayers[midiGroup])
                if (k >= 0 && (!linked || i == 4)) {
                    channel(i, partName[k], p.layerChannels[k]);
                    ++i;
                }
        } else {
            for (int i = 0; i < 3; ++i)
                channel(4 + i, "Extern " + String::charToString('A' + i), p.externChannels[i]);
        }
        toggle(7, "Local keyboard", p.localOn, [this](int) { p.localOn = !p.localOn; });
        toggle(8, "CC + NRPN", p.useNrpn, [this](int) { p.useNrpn = !p.useNrpn; });
        toggle(9, "Transpose MIDI output", p.transposeOut, [this](int) { p.transposeOut = !p.transposeOut; });
        auto mode = [&](int i, String name, std::atomic<int> &param) {
            constexpr const char *modes[] = {"Off", "Send", "Receive", "Send + Receive"};
            adjust(i, name, modes[param.load()], [&param](int d) { param = jlimit(0, 3, param.load() + d); });
        };
        mode(10, "Controllers", p.ctrlMode);
        mode(11, "Devices", p.deviceMode);
        mode(12, "Program change", p.pcMode);
        mode(13, "Preset library PC", p.pcExtMode);
        hint = "Select a section to edit its layer channels. Local keyboard returns to On when the project reopens.";
    } else if (settingsTab == auxTab) {
        titles[0] = "Auxiliary keyboard";
        titles[1] = "Assigned layers";
        channel(0, "MIDI channel", p.auxChannel);
        if (ready) {
            toggle(1, "Enable Aux KB", edit.auxEnabled, [this](int) { remember(); edit.auxEnabled = !edit.auxEnabled; });
            adjust(2, "Velocity curve", curves[edit.auxCurve], [this](int d) {
                remember();
                edit.auxCurve = (uint8)jlimit(0, 2, edit.auxCurve + d);
            });
            int i = 7;
            for (int k : {3, 4, 0, 1, 2, 5, 6})
                toggle(i++, partName[k], edit.auxMask & (1 << k), [this, k](int) {
                    remember();
                    edit.auxMask ^= 1 << k;
                });
        }
        hint = ready ? "The MIDI channel is global. Enable, curve and layer assignments are saved with the Program."
                     : "Waiting for the Program to load.";
    } else if (settingsTab == externTab) {
        int k = extLayer;
        int base = Piano::extBase(k);
        auto &l = edit.ext.layers[k];
        titles[0] = "External MIDI";
        titles[1] = extDevices ? "Send devices" : "Bank & controllers";
        adjust(0, "Layer", "Extern " + String::charToString('A' + k), [this](int d) {
            extLayer = jlimit(0, 2, extLayer + d);
        });
        channel(1, "MIDI channel", p.externChannels[k]);
        if (ready) {
            auto change = [this, k](int field, int value) {
                remember();
                editExtern(k, field, value);
            };
            toggle(2, "Extern mode", editRead(base + 80, 1), [change](int) { change(0, 0); });
            toggle(3, "Send on load", l.sendOnLoad, [change](int) { change(8, 0); });
            toggle(4, "Echo Global to Extern", edit.ext.echo, [this](int) { remember(); edit.ext.echo = !edit.ext.echo; });
            adjust(5, "Velocity curve", curves[l.velocity], [change, v = l.velocity](int d) { change(1, jlimit(0, 2, v + d)); });
            rows[6] = {Setting::action, "Edit assignments", extDevices ? "Bank & controllers" : "Send devices",
                       [this](int) { extDevices = !extDevices; }};
            if (extDevices) {
                constexpr const char *devices[] = {"Modulation wheel", "Aftertouch", "Control pedal", "Swell pedal",
                                                    "Volume pedal", "Pitch stick", "Sustain pedal"};
                for (int i = 0; i < 7; ++i) {
                    bool on = i < 5 ? (l.devices & (1 << i)) != 0 : editRead(base + (i == 5 ? 58 : 63), 1) != 0;
                    toggle(7 + i, devices[i], on, [change, i](int) { change(7, i); });
                }
            } else {
                auto number = [&](int field, String name, int v) {
                    adjust(5 + field, name, v < 0 ? String("Off") : String(v), [change, field, v](int d) {
                        int next = jlimit(field < 4 ? -1 : 0, field >= 5 ? 119 : 127, v + d);
                        if (next != v)
                            change(field, next < 0 ? 128 : next);
                    });
                };
                number(2, "Bank MSB", l.msb);
                number(3, "Bank LSB", l.lsb);
                number(4, "Program change", editRead(base + 111, 7));
                number(5, "CC number 1", l.cc[0]);
                number(6, "CC number 2", l.cc[1]);
            }
        }
        int ch = p.externChannels[k];
        hint = !ready ? "Waiting for the Program to load."
               : ch && ch == (p.globalChannel == 17 ? 1 : p.globalChannel.load()) ? "Shared Global channel. Echo is blocked."
               : "The MIDI channel is global. Extern assignments are saved with the Program.";
    } else if (settingsTab == mappingTab) {
        mappingPage(page);
    } else if (settingsTab == velocityTab) {
        velocityPage(page);
    } else {
        const bool local = p.output.perProgram;
        const bool quad = p.getTotalNumOutputChannels() == 4;
        titles[0] = quad ? "Audio outputs    /    1-2 + 3-4" : "Audio outputs    /    Stereo";
        titles[1] = "Routing";
        adjust(0, "Output gain", sign(p.output.gainDb) + " dB", [this](int d) {
            constexpr int range = OutputSettings::gainRangeDb;
            const int db = p.output.gainDb;
            p.output.gainDb = jlimit(-range, range, db + d);
            if (p.output.gainDb != db)
                p.updateHostDisplay(AudioProcessorListener::ChangeDetails{}.withNonParameterStateChanged(true));
        });
        toggle(1, "Limiter", p.output.limiter, [this](int) {
            p.output.limiter = !p.output.limiter;
            p.updateHostDisplay(AudioProcessorListener::ChangeDetails{}.withNonParameterStateChanged(true));
        });
        adjust(2, "Routing mode", local ? "Per Program" : "Global", [this](int d) { p.output.perProgram = d > 0; });
        if (local)
            for (int i = 0; i < 4; ++i)
                adjust(i + 3, outBus[i], outChannels[p.output.buses[i].load()], [this, i](int d) {
                    auto &v = p.output.buses[i];
                    v = jlimit(0, 6, v.load() + d);
                });
        if (!local || ready)
            for (int i = 0; i < 7; ++i) {
                int part = outOrder[i];
                adjust(7 + i, outNames[part], outputName(part, local), [this, part](int d) { changeRoute(part, d); });
            }
        hint = local && !ready ? "Waiting for the Program to load."
               : quad ? "Outputs 3-4 are active." : "Stereo host. Channels 3-4 are folded into 1-2.";
        hint += p.output.limiter ? "    Shift adjusts gain in 6 dB steps." : "    Limiter off. Peaks can exceed 0 dBFS.";
        if (settingsDefaultButton().contains(settingsPointer))
            hint = "Save only Output gain and Limiter for new instances. Existing projects keep their settings.";
    }
    return page;
}

void settingsHover(Point<float> a) {
    settingsPointer = a;
    const bool overDefaults = hasDefaultButton() && settingsDefaultButton().contains(a);
    if (settingsTab == velocityTab && velocityBox().expanded(9).contains(a)) {
        auto hit = velocityHit(velocityCurve(), a);
        setMouseCursor(hit.index < 0 ? MouseCursor::CrosshairCursor :
                       hit.bend ? MouseCursor::UpDownResizeCursor : MouseCursor::DraggingHandCursor);
        return repaint();
    }
    bool hot = toolbarAt(a) >= 0 || settingsPanic().contains(a) || (settingsTab == systemTab && managerButton().contains(a));
    for (auto port : ports)
        hot |= port.bounds().contains(a);
    for (int i = 0; i < (int)std::size(tabNames); ++i)
        hot |= settingsTabBox(i).contains(a);
    if (a.y >= 269) {
        auto page = settingsPage();
        for (int i = 0; i < 14; ++i) {
            auto &r = page.rows[i];
            hot |= r.change && (r.kind == Setting::select ? settingsRow(i) : settingsControl(i)).contains(a);
        }
    }
    setMouseCursor(hot || overDefaults ? MouseCursor::PointingHandCursor : MouseCursor::NormalCursor);
    repaint();
}
void mouseExit(const MouseEvent &) override {
    if (view == settingsView)
        settingsHover({-1, -1});
    else if (view == studioView)
        studioHover({-1, -1});
    else if (!view)
        mixHoverAt(-1);
}
void settingsInput(Point<float> a, int wheel, bool coarse = false) {
    if (!wheel) {
        if (isShowing() && !hasKeyboardFocus(false))
            grabKeyboardFocus();
        for (int i = 0; i < (int)std::size(tabNames); ++i)
            if (settingsTabBox(i).contains(a))
                return openSettings(i);
        for (auto port : ports)
            if (port.bounds().contains(a)) {
                if (port.tab == pedalsTab)
                    jack = port.pedal;
                return openSettings(port.tab);
            }
        if (settingsTab == systemTab && managerButton().contains(a)) return libraryView.open(Library::manager);
        if (hasDefaultButton() && settingsDefaultButton().contains(a)) {
            settingsReset = false;
            if (settingsTab == systemTab) {
                if (!saveWindowSize())
                    return flash("Window", "Could not save default size. Check write access to the settings folder.");
                return flash("Default window size saved", String(roundToInt(getWidth() / 12.f)) + "%");
            }
            if (!p.output.saveAsDefault())
                return flash("Output", "Could not save defaults. Check write access to the settings folder.");
            return flash("Saved for new instances", String(p.output.gainDb.load()) + " dB, Limiter " +
                         (p.output.limiter ? "On" : "Off"));
        }
        if (settingsPanic().contains(a)) {
            p.panic = true;
            settingsReset = false;
            return flash("MIDI", "All notes off");
        }
    }
    syncEditor();
    auto page = settingsPage();
    for (int i = 0; i < 14; ++i) {
        auto &r = page.rows[i];
        auto box = r.kind == Setting::select ? settingsRow(i) : settingsControl(i);
        if (!box.contains(a) || !r.change || (wheel && r.kind != Setting::step))
            continue;
        if (i != 13)
            settingsReset = false;
        recorded = false;
        const bool range = (settingsTab == velocityTab && i >= 7 && i <= 9) ||
                           (settingsTab == mappingTab && (i == 9 || i == 10));
        const int step = settingsTab == outputTab && i == 0 ? 6 : range ? 10 : 1;
        r.change((coarse ? step : 1) * (wheel ? wheel : a.x < box.getCentreX() ? -1 : 1));
        if (pending)
            commitPatch();
        repaint();
        return;
    }
    if (!wheel && settingsReset) {
        settingsReset = false;
        repaint();
    }
}

void paintSettings(Graphics &g) {
    constexpr int soft = 0xffadb6c1, line = 0xff383c43, accent = 0xffff8062, ice = 0xffcbe9f6;
    auto ink = [&](int rgb) { g.setColour(Colour((uint32)rgb)); };
    auto text = [&](SBox b, String s, float size, int colour = paper, int align = Justification::centredLeft) {
        ink(colour);
        g.setFont(FontOptions("Bahnschrift", size, Font::plain));
        g.drawText(s, b, Justification(align), true);
    };
    auto hot = [&](SBox b) { return b.contains(settingsPointer); };
    auto button = [&](SBox b, String s, bool active = false) {
        ink(active ? 0xff5b322a : hot(b) ? 0xff424850 : 0xff30353c);
        g.fillRoundedRectangle(b, 5);
        ink(active ? accent : hot(b) ? 0xff747c86 : 0xff50565f);
        g.drawRoundedRectangle(b.reduced(.5f), 5, 1);
        text(b, s, 16, active ? accent : paper, Justification::centred);
    };
    auto heading = [&](SBox b, String name) {
        ink(accent);
        g.fillRect(b.getX(), b.getCentreY() - 7, 3.f, 14.f);
        text(b.withTrimmedLeft(13), name.toUpperCase(), 15, soft);
    };
    g.fillAll(Colour(0xff1b1e23));
    g.drawImage(settingsBackdrop, SBox(0, 0, 1200, 190));
    g.setGradientFill(ColourGradient(Colour(0x00191c21), 0, 145, Colour(0xff202329), 0, 176, false));
    g.fillRect(0, 145, 1200, 31);
    ink(0xff202329);
    g.fillRect(0, 176, 1200, 48);
    ink(line);
    g.fillRect(0, 223, 1200, 1);
    g.fillRect(599, 246, 1, 327);
    g.fillRect(0, 587, 1200, 1);
    auto page = settingsPage();
    for (auto port : ports) {
        auto b = port.bounds();
        if (hot(b)) {
            ink(accent);
            g.drawRoundedRectangle(b.reduced(.5f), 3, 1);
            text({b.getCentreX() - 100, 150, 200, 23}, port.name, 15, paper, Justification::centred);
        } else if (settingsTab == port.tab && (port.tab != pedalsTab || jack == port.pedal)) {
            ink(accent);
            g.fillRoundedRectangle(b.withTop(141).reduced(1, 0), 1);
        }
    }
    for (int i = 0; i < (int)std::size(tabNames); ++i) {
        auto b = settingsTabBox(i);
        if (hot(b)) {
            ink(0xff2b3037);
            g.fillRect(b.reduced(1, 1));
        }
        bool active = settingsTab == i;
        text(b, tabNames[i], 19, active ? paper : soft, Justification::centred);
        if (active) {
            ink(accent);
            g.fillRoundedRectangle(b.reduced(17, 0).withTop(221), 1.5f);
        }
    }
    button(settingsPanic(), "All notes off");
    for (int col = 0; col < 2; ++col)
        heading(settingsRow(col * 7).translated(0, -37), page.heading[col]);
    if (hasDefaultButton())
        button(settingsDefaultButton(), settingsTab == systemTab ? "Save Default Size" : "Save as Default");
    if (settingsTab == systemTab) button(managerButton(), "Library Manager");
    for (int i = 0; i < 14; ++i) {
        auto &r = page.rows[i];
        auto row = settingsRow(i), b = settingsControl(i);
        if (r.kind == Setting::text && r.value.isEmpty()) {
            if (r.name.isNotEmpty())
                heading(row.translated(0, 5), r.name);
            continue;
        }
        if (r.kind == Setting::select) {
            if (r.state || hot(row)) {
                ink(r.state ? 0xff48302c : 0xff30353b);
                g.fillRoundedRectangle(row, 4);
            }
            text(row.withTrimmedLeft(12), r.name, 17, r.state ? accent : paper);
            text(row.withTrimmedRight(32), r.value, 16, soft, Justification::centredRight);
            auto c = row.getCentre().withX(row.getRight() - 15);
            ink(r.state ? accent : grey);
            g.drawLine(c.x - 3, c.y - 5, c.x + 2, c.y, 1.6f);
            g.drawLine(c.x + 2, c.y, c.x - 3, c.y + 5, 1.6f);
            continue;
        }
        if (r.name.isEmpty()) {
            text(row, r.value, 16, soft);
            continue;
        }
        text(row.withWidth(290), r.name, 17, r.kind == Setting::text ? soft : paper);
        if (r.kind == Setting::action) {
            button(b, r.value, r.state != 0);
        } else if (r.kind == Setting::step) {
            ink(0xff101418);
            g.fillRoundedRectangle(b, 5);
            for (int side : {0, 1}) {
                auto half = b.withWidth(120).translated(120.f * side, 0);
                auto key = b.withWidth(38).translated(202.f * side, 0);
                const bool disabled = i == 0 &&
                    ((settingsTab == systemTab && (side ? getWidth() + 1 >= maxWindowWidth() : getWidth() <= 900)) ||
                     (settingsTab == outputTab && p.output.gainDb == (side ? 1 : -1) * OutputSettings::gainRangeDb));
                ink(disabled ? 0xff23282d : hot(half) ? 0xff4d555f : 0xff343940);
                g.fillRoundedRectangle(key, 4);
                auto c = key.getCentre();
                ink(disabled ? grey : hot(half) ? paper : soft);
                g.drawLine(c.x - 5, c.y, c.x + 5, c.y, 1.6f);
                if (side)
                    g.drawLine(c.x, c.y - 5, c.x, c.y + 5, 1.6f);
            }
            text(b.reduced(40, 0), r.value, 17, ice, Justification::centred);
        } else if (r.kind == Setting::toggle) {
            text(b.withTrimmedRight(65), r.value, 16, r.state ? paper : soft, Justification::centredRight);
            auto track = b.withTrimmedLeft(190).reduced(0, 4);
            ink(r.state ? 0xffc54a34 : 0xff414750);
            g.fillRoundedRectangle(track, 12);
            ink(hot(b) || r.state ? paper : soft);
            g.fillEllipse(track.getX() + (r.state ? 29 : 3), track.getY() + 3, 18, 18);
        } else if (r.kind == Setting::meter) {
            auto track = b.withWidth(132).reduced(0, 12);
            ink(0xff101418);
            g.fillRoundedRectangle(track, 3);
            ink(green);
            g.fillRoundedRectangle(track.withWidth(track.getWidth() * jmax(0, r.state) / 127.f), 3);
            text(b, r.value, 17, ice, Justification::centredRight);
        } else {
            text(b, r.value, 16, soft, Justification::centredRight);
        }
    }
    if (settingsTab == velocityTab) paintVelocity(g);
    text({36, 589, 825, 30}, flashTop.isNotEmpty() ? flashTop + "    /    " + flashMid : page.hint, 15, soft);
    text({866, 589, 298, 30}, "Esc   /   " + String(previousView == studioView ? "Studio" : previousView ? "Panel" : "Stage 88"), 15, soft,
         Justification::centredRight);
}
