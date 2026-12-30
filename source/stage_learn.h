// Face. Right-click resolves the current encoder page and layer once.
// Learning then works independently of editor focus and Program selection.
using Binding = Piano::Binding;
using Dest = Piano::Destination;
using VelocityMap = Piano::VelocityMap;
int learnId = 0, learnSlot = -1, mapSlot = -1, mapPage = 0, curveDrag = -1;
uint32 mapRevision = 0;
int monitorStrike = 0;
unsigned monitorCount = 0;
bool conflict = false;
std::array<unsigned, 128> baseline{};
int contextId = 0, contextSlot = -1, contextGeneration = 0, contextFocus = 0;
SBox contextBox;
Point<float> contextPoint;
TextEditor exactValue;
bool enteringValue = false;
int lockedSource = -1;
bool morphLocked() const {
    return assignMorph >= 0 && lockedSource == assignMorph;
}

int mappedId(Point<float> a, bool shift = false) const {
    int hit = stripAt(a);
    if (hit == 27)
        return 145;
    if (hit >= 60 && hit <= 62)
        return 131 + hit - 60;
    if (hit >= 47 && hit <= 53)
        return faders[hit - 47];
    if (hit >= 40 && hit <= 46)
        return switches[hit - 40];
    int id = hardwareAt(a);
    if (id < 0) {
        int k = knob(a);
        return k <= 0 ? (k == 0 ? 97 : -1) : k == 6 ? 98 : 240 + k;
    }
    if (id == 235)
        return 131;
    if (shift && id == 197)
        return 290;
    if (id == 109 || id == 130 || id == 169)
        return id - 1;
    if (shift && id >= 174 && id <= 178) {
        constexpr int alternate[] = {286, 285, -1, 283, 284};
        return alternate[id - 174];
    }
    if (id < 170 || id > 172)
        return id;
    int i = id - 170;
    switch (synPage) {
    case 173:
        return i == 0 ? 272 : i == 1 ? 186 : 179;
    case 174:
        return i < 2 ? 273 + i : synP(0) ? -1 : 289;
    case 175:
        return 260 + i;
    case 176:
        return 269 + i;
    case 177:
        return 263 + i;
    case 178:
        return 266 + i;
    case 190:
        return synP(80) ? 280 + i : synP(0) ? (i == 2 ? 288 : -1) : (!i ? 287 : -1);
    case 195:
        return !synArpPage && i ? 277 + i : -1;
    case 196:
        return 275 + i;
    default:
        return -1;
    }
}
static bool morphable(int id) {
    return (id >= 88 && id <= 96) || id == 101 || (id >= 179 && id <= 185) || id == 191 || id == 194 ||
           (id >= 204 && id <= 209) || (id >= 213 && id <= 215) || id == 217 || id == 280 || id == 281 ||
           std::find(std::begin(faders), std::end(faders), id) != std::end(faders);
}
void lockMorph(int src) {
    lockedSource = assignMorph = src;
    shifted = latch = false;
    setWantsKeyboardFocus(true);
    if (isShowing())
        grabKeyboardFocus();
    flash("MORPH LOCK", morphSources[src], "Move controls  /  Esc to exit");
}
void paintMorphLock(Graphics &g) {
    if (!morphLocked())
        return;
    auto glow = [&](float x, float y, float w, float h, bool round) {
        SBox b(x - w / 2, y - h / 2, w, h);
        for (int k = 4; k > 0; --k) {
            auto halo = b.expanded(4.f * k);
            g.setColour(Colour(0xff009dff).withAlpha(.08f + .03f * (4 - k)));
            if (round)
                g.fillEllipse(halo);
            else
                g.fillRoundedRectangle(halo, 8 + k * 3.f);
        }
        g.setColour(Colour(0x4886e6ff));
        if (round)
            g.fillEllipse(b);
        else
            g.fillRoundedRectangle(b, 8);
        g.setColour(Colour(0xff8deaff));
        if (round)
            g.drawEllipse(b, 4);
        else
            g.drawRoundedRectangle(b, 8, 4);
    };
    for (int id = 88; id <= 231; ++id) {
        float x = centres[id][0], y = centres[id][1];
        if (id == assignMorph + 131)
            glow(x, y, 56, 42, false);
        if ((id == 170 || id == 171) && synPage == 190 && synP(80))
            glow(x, y, 72, 72, true);
        if (!morphable(id))
            continue;
        if (id <= 96) {
            if (drawbarPreset())
                glow(x, 665.f + 20 * barRead(id - 88), 59, 112, false);
        } else if (id == 101)
            glow(x, y, 72, 44, false);
        else if (isDial(id))
            glow(x, y, 74, 74, true);
        else
            for (int i = 0; i < 7; ++i)
                if (faders[i] == id)
                    glow(x, 536.f - 1.94f * p.level(i).load(), 61, 42, false);
    }
}
static String slotTitle(int i) {
    return "Ch " + String(i / 120 + 1) + "    CC " + String(i % 120);
}
static String scopeTitle(const Dest &d, int layer) {
    if (!d.scopes())
        return {};
    if (!layer)
        return "Follow focus";
    if (d.scopes() == 6) {
        const char *bus[] = {"Organ", "Piano A", "Piano B", "Synth A", "Synth B", "Synth C"};
        return bus[layer - 1];
    }
    return "Layer " + String::charToString('A' + layer - 1);
}
Piano::MidiFocus uiFocus() const {
    return {orgLayer, pnoLayer, synLayer, focused, sectionEdit, fxPianoGroup, fxSynthGroup};
}
int matchRoute(const Dest &d) const {
    int follow = -1;
    for (int i = 0; i < Piano::routeCount; ++i) {
        auto b = p.mappings->get(i);
        if (b.id != d.id)
            continue;
        if (b.layer == d.layer(uiFocus()))
            return i;
        if (!b.layer)
            follow = i;
    }
    return follow;
}
Binding candidate;
void stopLearn() {
    p.mappings->listen = -1;
    learnId = 0;
    learnSlot = -1;
    conflict = false;
    repaint();
}
void beginLearn(int id, int old = -1) {
    stopLearn();
    learnSlot = old;
    learnId = id;
    candidate = old >= 0 ? p.mappings->get(old) : Binding{id, Piano::destination(id)->layer(uiFocus())};
    p.mappings->listen = -2;
    setWantsKeyboardFocus(true);
    if (isShowing())
        grabKeyboardFocus();
    flashTop.clear();
    repaint();
}
void selectMapping(int slot) {
    mapSlot = slot;
    int pos = 0;
    for (int i = 0; i < slot; ++i)
        if (p.mappings->get(i).id)
            ++pos;
    mapPage = pos / 4;
}
void finishLearn(bool replace = false) {
    int slot = p.mappings->listen;
    if (slot < 0 || !learnId)
        return;
    auto old = p.mappings->get(slot);
    if (old.id && slot != learnSlot && (old.id != candidate.id || old.layer != candidate.layer) && !replace) {
        conflict = true;
        repaint();
        return;
    }
    if (learnSlot >= 0 && learnSlot != slot)
        p.mappings->set(learnSlot, {});
    if (!old.id || replace || learnSlot >= 0)
        p.mappings->set(slot, candidate);
    selectMapping(slot);
    stopLearn();
    flash(slotTitle(slot), Piano::destination(candidate.id)->name);
    p.updateHostDisplay(AudioProcessor::ChangeDetails().withNonParameterStateChanged(true));
}
void removeMapping(int slot) {
    p.mappings->set(slot, {});
    p.updateHostDisplay(AudioProcessor::ChangeDetails().withNonParameterStateChanged(true));
    flash("MIDI", "Mapping removed");
}
void controllerTick() {
    if (!contextId && !learnId && !morphLocked() && !(view == studioView && (stSplitOpen || stPicker || stPage != stEffects)) &&
        !(!view && (dockZones || dockSound)) && view != settingsView && getWantsKeyboardFocus()) {
        if (hasKeyboardFocus(false))
            giveAwayKeyboardFocus();
        setWantsKeyboardFocus(false);
    }
    if (contextId && (contextGeneration != generation || contextFocus != Piano::encodeFocus(uiFocus())))
        closeContext();
    if (learnId && p.mappings->listen == -1)
        stopLearn();
    if (learnId && !conflict)
        finishLearn();
    if (mapRevision != p.mappings->revision) {
        mapRevision = p.mappings->revision;
        repaint();
    }
    if (view == settingsView && settingsTab == velocityTab) {
        int v = p.lastStrike;
        unsigned count = p.strikes[v >> 8];
        if (monitorStrike != v || count != monitorCount) {
            monitorStrike = v;
            monitorCount = count;
            repaint();
        }
    }
}
static SBox learnBar() {
    return {250, 8, 700, 39};
}
void paintLearning(Graphics &g) {
    if (!learnId)
        return;
    auto bar = learnBar();
    g.setColour(Colour(0xff191e23));
    g.fillRoundedRectangle(bar, 6);
    g.setColour(Colour(0xffff926c));
    g.drawRoundedRectangle(bar, 6, 1);
    String msg =
        "MIDI Learn    /    " + String(Piano::destination(learnId)->name) + "    /    Move a controller";
    if (conflict) {
        int s = p.mappings->listen;
        if (s >= 0) {
            if (auto *old = Piano::destination(p.mappings->get(s).id))
                msg = slotTitle(s) + "    " + old->name + "   ->   " + Piano::destination(learnId)->name;
        }
        cap(g, {740, 14, 106, 27}, "Replace", true);
    }
    label(g, {265, 10, 468, 35}, msg, 17, paper, Justification::centredLeft);
    cap(g, {855, 14, 84, 27}, "Cancel", false);
}
void closeContext() {
    contextId = 0;
    enteringValue = false;
    exactValue.setVisible(false);
    repaint();
}
static bool isMorphSource(int id) { return id >= 131 && id <= 133; }
void openContext(int id, Point<float> a) {
    auto *d = Piano::destination(id);
    if (!d || !p.programReady())
        return;
    contextGeneration = generation;
    contextFocus = Piano::encodeFocus(uiFocus());
    contextId = id;
    contextSlot = matchRoute(*d);
    contextPoint = {-1, -1};
    float h = isMorphSource(id) ? 304.f : morphable(id) && (id > 96 || drawbarPreset()) ? 244.f : 192.f;
    if (isMorphSource(id) && view == studioView)
        a = {a.x - 137, 444 - h};
    contextBox = {jlimit(8.f, 918.f, a.x), jlimit(6.f, 614.f - h, a.y), 274, h};
    setWantsKeyboardFocus(true);
    if (isShowing())
        grabKeyboardFocus();
    repaint();
}
SBox contextRow(int i) const {
    return contextBox.withTrimmedTop(44).withHeight(28).translated(0, 28.f * i).reduced(7, 0);
}
void paintContext(Graphics &g) {
    if (!contextId)
        return;
    auto &d = *Piano::destination(contextId);
    g.setColour(Colour(0x60000000));
    g.fillRoundedRectangle(contextBox.translated(1, 4).expanded(3), 9);
    g.setColour(Colour(0xff20242a));
    g.fillRoundedRectangle(contextBox, 7);
    g.setColour(Colour(0xff565d65));
    g.drawRoundedRectangle(contextBox, 7, 1);
    auto head = contextBox.withHeight(41).reduced(16, 0);
    label(g, head.withTrimmedRight(72), d.name, 18, paper, Justification::centredLeft);
    String code = d.group == 0                   ? "CC " + String(d.number)
                  : d.group == 2 || d.group == 3 ? "NRPN " + String(d.group) + "/" + String(d.number)
                                                 : String();
    label(g, head.withTrimmedLeft(head.getWidth() - 81), code, 14, grey, Justification::centredRight);
    auto row = [&](int i, String name, String value = {}, bool enabled = true) {
        SBox r = contextRow(i);
        if (enabled && r.contains(contextPoint)) {
            g.setColour(Colour(0xff444c56));
            g.fillRoundedRectangle(r, 4);
        }
        label(g, r.reduced(9, 0), name, 16, enabled ? (i == 0 ? red : paper) : 0xff737a82,
              Justification::centredLeft);
        label(g, r.reduced(9, 0), value, 14, grey, Justification::centredRight);
    };
    row(0, "MIDI Learn", contextSlot >= 0 ? slotTitle(contextSlot) : "");
    row(1, "MIDI Mapping", "Settings");
    row(2, "Remove mapping", {}, contextSlot >= 0);
    if (!enteringValue)
        row(3, editEndpoint(d.id) ? "Enter endpoint..." : "Enter value...", String(menuValue(d.id)) + " / 127");
    row(4, editEndpoint(d.id) ? "Clear this endpoint" : "Reset to default");
    if (isMorphSource(contextId)) {
        const bool used = hasMorphSource(contextId - 131);
        label(g, contextRow(5).reduced(9, 0), "MORPH ASSIGNMENTS", 13, grey, Justification::centredLeft);
        row(6, "Copy", used ? "All layers" : "Empty", used);
        row(7, "Paste", copiedMorph.source < 0 ? String() : "From " + String(morphSources[copiedMorph.source]),
            copiedMorph.source >= 0);
        row(8, "Clear", "All layers", used);
    } else if (morphable(contextId) && (contextId > 96 || drawbarPreset())) {
        label(g, contextRow(5).reduced(9, 0), "EDIT MORPH ENDPOINT", 13, grey, Justification::centredLeft);
        for (int i = 0; i < 3; ++i) {
            auto box = contextRow(6).withWidth(86).translated(87.f * i, 0).reduced(2, 2);
            cap(g, box, morphSources[i], box.contains(contextPoint) || assignMorph == i);
        }
    }
}
// The context menu edits the same endpoint the panel is previewing.
// A negative input removes only the selected source's offset.
bool editEndpoint(int id) const {
    return assignMorph >= 0 && morphable(id) && (id > 96 || drawbarPreset());
}
int endpointValue(int id) const {
    if (id == 101)
        return edit.organOptions & (8 << assignMorph) ? 127 : 0;
    if (id <= 96) {
        int j = id - 88;
        return (meterValue(barRead(j), organBits(orgLayer) + 36 + j * 19, 5, 8) * 127 + 4) / 8;
    }
    auto &d = *Piano::destination(id);
    if (d.live >= 10 && d.live < 17) {
        int i = d.live - 10;
        return meterValue(meterLevelBase(i, p.level(i).load()), levelsAt[i] + 7, 8, 127);
    }
    auto a = Piano::MidiMap::resolve(*d.field(), edit, uiFocus());
    int base = p.targetValue(d, uiFocus(), edit);
    return meterValue(base, a.offset + (id == 213 ? 14 : 7), 8, 127);
}
void setEndpoint(int id, int v, bool continuous = false) {
    if (!continuous) recorded = false;
    auto &d = *Piano::destination(id);
    if (id == 101) {
        int mask = 8 << assignMorph;
        if (bool(edit.organOptions & mask) != (v >= 64)) {
            remember();
            edit.organOptions ^= mask;
        }
    } else if (id <= 96) {
        int j = id - 88;
        int delta = v < 0 ? 0 : (8 * v + 63) / 127 - barRead(j);
        editWrite(organBits(orgLayer) + 36 + j * 19 + 5 * assignMorph, 5, 8 + delta);
    } else if (d.live >= 10 && d.live < 17) {
        int i = d.live - 10;
        int base = meterLevelBase(i, p.level(i).load());
        editWrite(levelsAt[i] + 7 + 8 * assignMorph, 8, v < 0 ? 127 : 127 + v - base);
    } else {
        auto a = Piano::MidiMap::resolve(*d.field(), edit, uiFocus());
        int offset = (id == 213 ? 14 : 7) + 8 * assignMorph;
        int delta = v < 0 ? 0 : v - p.targetValue(d, uiFocus(), edit);
        if (a.area == Piano::MidiMap::effects)
            fxWrite(d.field()->offset + offset, 8, 127 + delta);
        else
            synWrite(a.offset + offset, 8, 127 + delta);
    }
    commitPatch();
    flash("MORPH", d.name, v < 0 ? "Cleared" : String(endpointValue(id)) + " / 127");
}
int menuValue(int id) const {
    return editEndpoint(id) ? endpointValue(id) : p.targetValue(*Piano::destination(id), uiFocus(), edit);
}
void setPanelValue(int id, int value, bool continuous = false) {
    if (editEndpoint(id))
        return setEndpoint(id, value, continuous);
    auto &d = *Piano::destination(id);
    auto f = uiFocus();
    int k = d.live;
    bool reset = value < 0;
    if (reset) {
        if (k >= 0 && k < 6)
            value = roundToInt(defaults[k] * 127);
        else if (k >= 10 && k <= 16)
            value = k == 10 ? 127 : 88;
        else if (k >= 20 && k <= 26)
            value = k == 20 ? 127 : 0;
        else if (k >= 30)
            value = k == 40 ? 20 : k == 51 ? 127 : 0;
        else {
            EditState init;
            em_init_base(init.io.base);
            if (id >= 88 && id <= 96)
                value = id < 91 ? 127 : 0;
            else
                value = p.targetValue(d, f, init);
        }
    }
    if (!continuous) recorded = false;
    if (k >= 0 && k < 6) {
        auto *q = p.knobs[k];
        if (!continuous) q->beginChangeGesture();
        setMacro(k, reset ? defaults[k] : value / 127.f);
        if (!continuous) q->endChangeGesture();
    } else if (k >= 10 && k <= 16)
        automate(Piano::levelParam + k - 10, (value * 100 + 63) / 127, continuous);
    else if (k >= 20 && k <= 26) {
        int n = k - 20;
        if (((p.layers[p.scene.load()] & (1 << n)) != 0) != (value >= 64)) {
            const ScopedValueSetter<bool> add(addLayer, true), normal(shifted, false);
            layerButton(n, false);
        }
    } else if (k >= 30 && k <= 32)
        automate(Piano::morphParam + k - 30, value, continuous);
    else if (k == 40)
        automate(Piano::driveParam, value, continuous);
    else if (k == 43)
        automate(Piano::sceneParam, value >= 64);
    else if (k >= 41) {
        if ((p.targetValue(d, f, edit) >= 64) != (value >= 64)) {
            const ScopedValueSetter<bool> normal(shifted, false);
            if (k >= 50)
                sectionButton(k - 50, false);
            else {
                const ScopedValueSetter<int> base(assignMorph, -1);
                rotorAction(id);
            }
        }
    } else if (id >= 88 && id <= 96)
        barWrite(id - 88, (value * 8 + 63) / 127);
    else {
        auto a = Piano::MidiMap::resolve(*d.field(), edit, f);
        int code = Piano::fieldCode(a, edit, value);
        remember();
        Piano::MidiMap::write(edit, f, *d.field(), code);
    }
    commitPatch();
    flash(d.name, String(value) + " / 127");
}
void contextInput(Point<float> a) {
    int id = contextId;
    if (contextRow(3).contains(a)) {
        enteringValue = true;
        auto b = contextRow(3).translated(0, 52).transformedBy(
            AffineTransform::scale(getWidth() / 1200.f, getHeight() / 672.f));
        exactValue.setBounds(b.toNearestInt());
        exactValue.setInputRestrictions(3, "0123456789");
        exactValue.setText(String(menuValue(id)), false);
        exactValue.setVisible(true);
        if (isShowing())
            exactValue.grabKeyboardFocus();
        exactValue.selectAll();
        return;
    }
    if (isMorphSource(id) && contextBox.contains(a) && a.y >= contextRow(5).getY()) {
        int src = id - 131;
        bool paste = contextRow(7).contains(a);
        if (contextRow(6).contains(a) && hasMorphSource(src))
            copyMorphSource(src);
        else if ((paste && copiedMorph.source >= 0) || (contextRow(8).contains(a) && hasMorphSource(src))) {
            recorded = false;
            if (assignMorph == src) {
                lockedSource = assignMorph = -1;
                flashTop.clear();
            }
            replaceMorphSource(src, paste ? &copiedMorph : nullptr);
            commitPatch();
        } else
            return;
        return closeContext();
    }
    closeContext();
    if (contextRow(0).contains(a))
        beginLearn(id, contextSlot);
    else if (contextRow(1).contains(a)) {
        if (contextSlot >= 0)
            selectMapping(contextSlot);
        openSettings(mappingTab);
    } else if (contextRow(2).contains(a) && contextSlot >= 0) {
        removeMapping(contextSlot);
    } else if (contextRow(4).contains(a))
        setPanelValue(id, -1);
    else if (morphable(id) && (id > 96 || drawbarPreset()) && contextRow(6).contains(a)) {
        int src = jlimit(0, 2, int((a.x - contextRow(6).getX()) / 87));
        lockMorph(src);
        flash("MORPH LOCK", morphSources[src], Piano::destination(id)->name);
    }
}

void controllerFile(bool save) {
    browser = std::make_unique<FileChooser>(
        save ? "Save controller profile" : "Open controller profile",
        save ? presetFolder.getChildFile("Keyboard.embermidi") : presetFolder, "*.embermidi");
    int mode = save ? FileBrowserComponent::saveMode | FileBrowserComponent::warnAboutOverwriting
                    : FileBrowserComponent::openMode;
    browser->launchAsync(mode | FileBrowserComponent::canSelectFiles,
                         [self = Component::SafePointer<Face>(this), save](const FileChooser &fc) {
                             auto file = fc.getResult();
                             if (!self || file == File{})
                                 return;
                             if (save) {
                                 XmlElement xml("EmberControllers");
                                 self->p.saveControllers(xml);
                                 if (!file.hasFileExtension("embermidi"))
                                     file = file.withFileExtension("embermidi");
                                 self->flash("PROFILE", xml.writeTo(file) ? "Saved" : "Save failed");
                             } else {
                                 auto xml = file.getSize() <= 1024 * 1024 ? XmlDocument::parse(file) : nullptr;
                                 if (!xml || !self->p.restoreControllers(xml.get()))
                                     return self->flash("PROFILE", "Invalid file");
                                 self->mapSlot = -1;
                                 self->mapPage = 0;
                                 self->flash("PROFILE", file.getFileNameWithoutExtension());
                                 self->p.updateHostDisplay(
                                     AudioProcessor::ChangeDetails().withNonParameterStateChanged(true));
                             }
                         });
}
void mappingPage(SettingsPage &page) {
    int count = 0, first = -1;
    auto &r = page.rows;
    for (int i = 0; i < Piano::routeCount; ++i) {
        auto b = p.mappings->get(i);
        if (!b.id)
            continue;
        int pos = count++ - 4 * mapPage;
        if (pos < 0 || pos >= 4)
            continue;
        if (first < 0)
            first = i;
        auto &d = *Piano::destination(b.id);
        r[pos] = {Setting::select, slotTitle(i), d.name, [this, i](int) { mapSlot = i; }, i == mapSlot};
    }
    int pages = jmax(1, (count + 3) / 4);
    if (mapPage >= pages) {
        mapPage = pages - 1;
        page = {};
        return mappingPage(page);
    }
    if (mapSlot < 0 || !p.mappings->get(mapSlot).id)
        mapSlot = first;
    for (int i = 0; i < 4; ++i)
        if (r[i].kind == Setting::select)
            r[i].state = r[i].name == slotTitle(mapSlot);
    page.heading[0] = "MIDI Mapping    /    " + String(count);
    page.heading[1] = "Assignment";
    page.hint =
        "Right-click a panel control and choose MIDI Learn. A mapping takes priority over the factory CC.";
    if (!count) {
        r[0] = {Setting::text, {}, "Right-click a dial, fader, switch or Morph source."};
        r[1] = {Setting::text, {}, "Choose MIDI Learn, then move a hardware controller."};
        r[7] = {Setting::text, {}, "Select a mapping to edit its range and response."};
        r[8] = {Setting::text, {}, "Profiles include both mappings and the velocity curve."};
    }
    r[4] = {Setting::step, "Page", String(mapPage + 1) + " / " + String(pages), [this, pages](int delta) {
                mapPage = jlimit(0, pages - 1, mapPage + delta);
                mapSlot = -1;
            }};
    r[5] = {Setting::action, "Controller profile", "Open profile...", [this](int) { controllerFile(false); }};
    r[6] = {Setting::action, "Mappings + velocity", "Save profile...", [this](int) { controllerFile(true); }};
    if (mapSlot < 0)
        return;
    const int slot = mapSlot;
    auto b = p.mappings->get(slot);
    auto *d = Piano::destination(b.id);
    if (!d)
        return;
    page.heading[1] = String(d->name) + "    /    " + slotTitle(slot);
    auto change = [this, slot, b](auto editValue) mutable {
        editValue(b);
        p.mappings->set(slot, b);
        p.updateHostDisplay(AudioProcessor::ChangeDetails().withNonParameterStateChanged(true));
    };
    if (d->scopes()) {
        r[7] = {Setting::step, "Target", scopeTitle(*d, b.layer), [change, d](int step) mutable {
                    change([&](Binding &x) { x.layer = jlimit(0, d->scopes(), x.layer + step); });
                }};
    } else
        r[7] = {Setting::text, "Target", d->name};
    constexpr const char *modes[] = {"Absolute", "Relative 1 / 127", "Relative 65 / 63"};
    r[8] = {Setting::step, "Encoder", modes[b.mode],
            [change](int n) mutable { change([&](Binding &x) { x.mode = jlimit(0, 2, x.mode + n); }); }};
    for (int k = 0; k < 2; ++k)
        r[9 + k] = {Setting::step, k ? "Maximum" : "Minimum", String(k ? b.high : b.low),
                    [change, k](int n) mutable {
                        change([&](Binding &x) {
                            if (k)
                                x.high = jlimit(x.low, 127, x.high + n);
                            else
                                x.low = jlimit(0, x.high, x.low + n);
                        });
                    }};
    // Pair direction and taper in one step selector, keeping both ends explicit.
    constexpr const char *shapes[] = {"Soft",         "Linear",         "Hard",
                                      "Reverse soft", "Reverse linear", "Reverse hard"};
    constexpr const char *speeds[] = {"Fast",         "Normal",         "Fine",
                                      "Reverse fast", "Reverse normal", "Reverse fine"};
    r[11] = {Setting::step, b.mode ? "Direction / speed" : "Direction / curve",
             (b.mode ? speeds : shapes)[b.curve + 3 * b.reverse], [change](int n) mutable {
                 change([&](Binding &x) {
                     int i = jlimit(0, 5, x.curve + 3 * x.reverse + n);
                     x.curve = i % 3;
                     x.reverse = i >= 3;
                 });
             }};
    if (!b.mode)
        r[12] = {Setting::toggle, "Soft takeover", b.pickup ? "On" : "Off",
                 [change](int) mutable { change([](Binding &x) { x.pickup = !x.pickup; }); }, b.pickup};
    r[13] = {Setting::action, "Replace controller", "Learn again",
             [this, b, slot](int) { beginLearn(b.id, slot); }};
    // Remove from the list even when its original panel page isn't visible.
    page.hint = "The selected CC overrides its factory action on this channel. Right-click its row to remove.";
}
static SBox velocityBox() {
    return {73, 280, 481, 229};
}
VelocityMap velocityCurve() const { return p.velocityMap.load(); }
void writeVelocity(const VelocityMap &a) {
    p.velocityMap.store(a);
    p.updateHostDisplay(AudioProcessor::ChangeDetails().withNonParameterStateChanged(true));
    repaint();
}
static Point<float> velocityPos(float x, float y) {
    auto b = velocityBox();
    return {b.getX() + (x - 1) * b.getWidth() / 126, b.getBottom() - (y - 1) * b.getHeight() / 126};
}
static int velocityX(float x) {
    auto b = velocityBox();
    return jlimit(1, 127, 1 + roundToInt((x - b.getX()) * 126 / b.getWidth()));
}
struct VelocityHit {
    int index = -1;
    bool bend = false;
};
static VelocityHit velocityHit(const VelocityMap &m, Point<float> a) {
    VelocityHit hit;
    float nearest = 10;
    for (int i = 0; i < (int)m.nodes.size(); ++i) {
        const auto &n = m.nodes[i];
        float d = a.getDistanceFrom(velocityPos(n.x, n.y));
        if (d < nearest) {
            hit = {i, false};
            nearest = d;
        }
    }
    if (hit.index >= 0)
        return hit;
    // Measure screen distance so even steep segments are easy to catch.
    nearest = 8;
    for (int i = 0; i + 1 < (int)m.nodes.size(); ++i) {
        const auto &l = m.nodes[i], &r = m.nodes[i + 1];
        auto from = velocityPos(l.x, l.y);
        if (l.y == r.y || a.x < from.x - 8 || a.x > velocityPos(r.x, r.y).x + 8)
            continue;
        for (int x = l.x + 1; x <= r.x; ++x) {
            auto to = velocityPos(x, m.value(x));
            float d = a.getDistanceFrom(Line<float>(from, to).findNearestPointTo(a));
            if (d < nearest) {
                hit = {i, true};
                nearest = d;
            }
            from = to;
        }
    }
    return hit;
}
bool curveBend = false, curveFine = false;
Point<float> curveOrigin;
VelocityMap curveStart;
void removeVelocityNode(VelocityMap &m, int i) {
    if (i == 0 || i + 1 == (int)m.nodes.size())
        m.nodes[i].y = m.nodes[i].x;
    else {
        m.nodes.erase(m.nodes.begin() + i);
        m.nodes[i - 1].bend = 0;
    }
    m.fixed = 0;
    writeVelocity(m);
}
void doubleVelocity(Point<float> a) {
    auto m = velocityCurve();
    auto hit = velocityHit(m, a);
    if (hit.index >= 0 && !hit.bend)
        return removeVelocityNode(m, hit.index);
    int x = velocityX(a.x), i = m.segment((float)x);
    auto &l = m.nodes[i];
    const auto &r = m.nodes[i + 1];
    if (x <= l.x || x >= r.x)
        return flash("VELOCITY", "Drag the existing point or choose another input.");
    if ((int)m.nodes.size() >= VelocityMap::maxNodes)
        return flash("VELOCITY", "16 points. Remove a point before adding another.");
    auto b = velocityBox();
    int y = jlimit(l.y, r.y, 1 + roundToInt((b.getBottom() - a.y) * 126 / b.getHeight()));
    // Split the rational segment so placing a node on it preserves its shape.
    const float k = .009f * l.bend, ratio = (1 + k) / (1 - k);
    const float left = 1 + (ratio - 1) * (x - l.x) / (r.x - l.x);
    auto bend = [](float z) { return jlimit(-100, 100, roundToInt((z - 1) / (z + 1) / .009f)); };
    l.bend = bend(left);
    m.nodes.insert(m.nodes.begin() + i + 1, {x, y, bend(ratio / left)});
    m.fixed = 0;
    writeVelocity(m);
}
void startVelocity(Point<float> a, ModifierKeys mods) {
    flashTop.clear();
    settingsPointer = a;
    auto m = velocityCurve();
    auto hit = velocityHit(m, a);
    if (hit.index < 0)
        return repaint();
    if (mods.isPopupMenu()) {
        if (!hit.bend)
            return removeVelocityNode(m, hit.index);
        m.nodes[hit.index].bend = 0;
        m.fixed = 0;
        return writeVelocity(m);
    }
    curveDrag = hit.index;
    curveBend = hit.bend;
    curveFine = mods.isShiftDown();
    curveStart = m;
    curveOrigin = a;
    repaint();
}
void dragVelocity(Point<float> a, bool fine) {
    settingsPointer = a;
    auto m = velocityCurve();
    const int i = curveDrag, last = (int)m.nodes.size() - 1;
    if (curveStart.nodes.size() != m.nodes.size() || i < 0 || i > last || (curveBend && i == last)) {
        curveDrag = -1;
        return;
    }
    if (fine != curveFine) {
        curveFine = fine;
        curveStart = m;
        curveOrigin = a;
    }
    auto delta = (a - curveOrigin) * (fine ? .2f : 1.f);
    auto b = velocityBox();
    auto &n = m.nodes[i];
    const auto &start = curveStart.nodes[i];
    if (curveBend) {
        float height = (m.nodes[i + 1].y - n.y) * b.getHeight() / 126;
        n.bend = jlimit(-100, 100, start.bend - roundToInt(delta.y * 100 / jmax(36.f, height * .45f)));
    } else {
        if (i && i < last)
            n.x = jlimit(m.nodes[i - 1].x + 1, m.nodes[i + 1].x - 1,
                         start.x + roundToInt(delta.x * 126 / b.getWidth()));
        n.y = jlimit(i ? m.nodes[i - 1].y : 1, i < last ? m.nodes[i + 1].y : 127,
                     start.y - roundToInt(delta.y * 126 / b.getHeight()));
    }
    m.fixed = 0;
    if (m != velocityCurve())
        writeVelocity(m);
}
void fitVelocity() {
    unsigned total = 0, histogram[128]{};
    for (int i = 1; i < 128; ++i) {
        histogram[i] = p.strikes[i].load() - baseline[i];
        total += histogram[i];
    }
    if (total < 12)
        return flash("CALIBRATE", "Play at least 12 notes from soft to loud");
    auto percentile = [&](unsigned rank) {
        unsigned sum = 0;
        for (int i = 1; i < 128; ++i)
            if ((sum += histogram[i]) > rank)
                return i;
        return 127;
    };
    int lo = percentile(total / 20), hi = percentile(total - 1 - total / 20);
    if (hi - lo < 12)
        return flash("CALIBRATE", "Play a wider dynamic range");
    VelocityMap a;
    if (lo > 1)
        a.nodes.insert(a.nodes.end() - 1, {lo, 1});
    if (hi < 127)
        a.nodes.insert(a.nodes.end() - 1, {hi, 127});
    writeVelocity(a);
    flash("CALIBRATED", String(lo) + " - " + String(hi) + "   /   " + String(total) + " notes");
}
void velocityPage(SettingsPage &page) {
    page.heading[0] = "Note velocity    /    Input to output";
    page.heading[1] = "Keyboard response";
    auto &r = page.rows;
    auto m = velocityCurve();
    r[7] = {Setting::step, "Minimum", String(m.floor), [this, m](int d) mutable {
                m.floor = jlimit(1, m.ceiling, m.floor + d);
                writeVelocity(m);
            }};
    r[8] = {Setting::step, "Maximum", String(m.ceiling), [this, m](int d) mutable {
                m.ceiling = jlimit(m.floor, 127, m.ceiling + d);
                writeVelocity(m);
            }};
    r[9] = {Setting::step, "Fixed velocity", m.fixed ? String(m.fixed) : String("Off"),
            [this, m](int d) mutable {
                m.fixed = jlimit(0, 127, m.fixed + d);
                writeVelocity(m);
            }};
    r[10] = {Setting::action, "Curve and limits", "Reset to linear", [this](int) { writeVelocity({}); }};
    r[11] = {Setting::action, "Input histogram", "Clear history", [this](int) {
                 for (int i = 1; i < 128; ++i)
                     baseline[i] = p.strikes[i].load();
                 flash("VELOCITY", "Play at least 12 notes from soft to loud");
             }};
    r[12] = {Setting::action, "Use played range", "Auto fit", [this](int) { fitVelocity(); }};
    r[13] = {Setting::action, "Controller profile", "MIDI Mapping", [this](int) { openSettings(mappingTab); }};
    page.hint = "Double-click to add or remove a point. Drag a line to bend it. Shift for fine control.";
    if (velocityBox().expanded(9).contains(settingsPointer)) {
        auto hit = velocityHit(m, settingsPointer);
        if (hit.index >= 0)
            page.hint = hit.bend ? "Drag up or down to bend. Right-click to straighten. Shift for fine control."
                : hit.index == 0 || hit.index + 1 == (int)m.nodes.size()
                    ? "Drag vertically. Double-click or right-click to reset this endpoint."
                    : "Drag to change input and output. Shift for fine control. Double-click or right-click to remove.";
    }
}
void paintVelocity(Graphics &g) {
    auto b = velocityBox();
    auto m = velocityCurve();
    auto x = [](float v) { return velocityPos(v, 1).x; };
    auto y = [](float v) { return velocityPos(1, v).y; };
    g.setColour(Colour(0xff11161b));
    g.fillRoundedRectangle(b.expanded(9), 6);
    for (int v : VelocityMap::anchors) {
        g.setColour(Colour(0xff303840));
        g.drawLine(x(v), b.getY(), x(v), b.getBottom(), 1);
        g.drawLine(b.getX(), y(v), b.getRight(), y(v), 1);
        label(g, {28, y(v) - 10, 31, 20}, String(v), 14, grey);
        label(g, {x(v) - 18, 519, 36, 18}, String(v), 14, grey);
    }
    unsigned peak = 1, total = 0, hist[128]{};
    for (int i = 1; i < 128; ++i) {
        hist[i] = p.strikes[i].load() - baseline[i];
        total += hist[i];
        peak = jmax(peak, hist[i]);
    }
    g.setColour(Colour(0xff41718a));
    for (int i = 1; i < 128; ++i)
        if (hist[i])
            g.fillRect(x(i) - 1.4f, b.getBottom() - 80.f * hist[i] / peak, 2.8f, 80.f * hist[i] / peak);
    g.setColour(Colour(0xff727f87));
    g.drawLine(x(1), y(1), x(127), y(127), 1);
    auto hit = curveDrag >= 0 ? VelocityHit{curveDrag, curveBend} : velocityHit(m, settingsPointer);
    const int count = (int)m.nodes.size();
    if (hit.index >= count - (hit.bend ? 1 : 0))
        hit = {};
    const bool hover = curveDrag >= 0 || b.expanded(9).contains(settingsPointer);
    const bool limited = m.fixed || m.floor > 1 || m.ceiling < 127;
    Path raw, path;
    for (int k = 0; k <= 504; ++k) {
        float v = 1 + k * .25f, value = m.value(v);
        float out = m.fixed ? (float)m.fixed : jlimit((float)m.floor, (float)m.ceiling, value);
        if (!k) {
            raw.startNewSubPath(x(v), y(value));
            path.startNewSubPath(x(v), y(out));
        } else {
            raw.lineTo(x(v), y(value));
            path.lineTo(x(v), y(out));
        }
    }
    auto fill = path;
    fill.lineTo(b.getBottomRight());
    fill.lineTo(b.getBottomLeft());
    fill.closeSubPath();
    g.setGradientFill(ColourGradient(Colour(0x30ff845e), 0, b.getY(), Colour(0x04ff845e), 0, b.getBottom(), false));
    g.fillPath(fill);
    if (limited) {
        g.setColour(Colour(0xff89939c));
        g.strokePath(raw, PathStrokeType(1.4f));
    }
    g.setColour(Colour(0xffff8665));
    g.strokePath(path, PathStrokeType(2.4f));
    String status = String(count) + " points";
    if (hover) {
        int input = velocityX(settingsPointer.x);
        float vx = input, vy = m.map(input);
        if (hit.index >= 0) {
            const auto &n = m.nodes[hit.index];
            vx = hit.bend ? .5f * (n.x + m.nodes[hit.index + 1].x) : (float)n.x;
            vy = m.value(vx);
            status = hit.bend ? String("BEND   ") + (n.bend > 0 ? "+" : "") + String(n.bend) + "%"
                              : "IN   " + String(n.x) + "     OUT   " + String(n.y);
        } else {
            status = "IN   " + String(input) + "     OUT   " + String(m.map(input));
        }
        g.setColour(Colour(0x88dce9ee));
        g.drawLine(b.getX(), y(vy), x(vx), y(vy));
        g.drawLine(x(vx), y(vy), x(vx), b.getBottom());
        if (hit.index < 0)
            g.fillEllipse(x(vx) - 3, y(vy) - 3, 6, 6);
    }
    label(g, {350, 236, 207, 28}, status, 15, hover ? 0xffffb39d : grey, Justification::centredRight);
    for (int i = 0; i < count; ++i) {
        const auto &n = m.nodes[i];
        auto dot = [&](float vx, float vy, bool bend) {
            bool active = hit.index == i && hit.bend == bend;
            float radius = (bend ? 3.6f : 5.f) + (active ? 1.5f : 0.f);
            SBox disc(x(vx) - radius, y(vy) - radius, 2 * radius, 2 * radius);
            if (active) {
                g.setColour(Colour(0x37ff9674));
                g.fillEllipse(disc.expanded(5));
            }
            g.setColour(Colour(0xff11161b));
            g.fillEllipse(disc.expanded(1));
            g.setColour(Colour(active || bend ? 0xffff9a7a : 0xffedf4fa));
            if (bend)
                g.drawEllipse(disc, 1.8f);
            else
                g.fillEllipse(disc);
        };
        dot(n.x, n.y, false);
        if (i + 1 < count && m.nodes[i + 1].x - n.x >= 6 && m.nodes[i + 1].y != n.y) {
            float mid = (n.x + m.nodes[i + 1].x) * .5f;
            dot(mid, m.value(mid), true);
        }
    }
    int last = p.lastStrike, in = last >> 8, out = last & 127;
    if (in && total) {
        g.setColour(Colour((uint32)green));
        g.drawEllipse(x(in) - 7, y(out) - 7, 14, 14, 2);
    }
    label(g, {65, 542, 305, 28}, total ? "IN   " + String(in) + "       OUT   " + String(out) : "Play a note",
          17, green, Justification::centredLeft);
    label(g, {365, 542, 190, 28}, String(total) + " notes", 16, grey, Justification::centredRight);
}
