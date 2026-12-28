// Included in Face. Track the focused layer and edit the active Program.
int focused = 0, orgLayer = 0, pnoLayer = 0, synLayer = 0;
bool shifted = false, latch = false;
EditState edit;
// A single cursor splits completed edits from redo entries. Swapping only the
// touched controls keeps unrelated host automation and performance input live.
struct HistoryEntry {
    std::unique_ptr<EditState> program;
    bool pianoGroup{}, synthGroup{};
    std::optional<int> controls[Piano::automationCount], layers[2];
    std::optional<float> macros[6];
};
std::deque<HistoryEntry> history;
size_t historyCursor = 0;
bool canUndo() const { return historyCursor > 0; }
bool canRedo() const { return historyCursor < history.size(); }
HistoryEntry &beginEdit() {
    if (!recorded) {
        history.resize(historyCursor);
        if (history.size() == 64)
            history.pop_front();
        history.emplace_back();
        historyCursor = history.size();
        recorded = true;
    }
    return history.back();
}
void rememberLayer(int scene) {
    auto &v = beginEdit().layers[scene];
    if (!v)
        v = p.layers[scene].load();
}
void rememberControl(int index) {
    auto &v = beginEdit().controls[index];
    if (!v)
        v = p.automation[index]->target.load();
}
void setMacro(int index, float value) {
    auto *q = p.knobs[index];
    if (q->get() == value)
        return;
    auto &v = beginEdit().macros[index];
    if (!v)
        v = q->get();
    q->setValueNotifyingHost(value);
}
// Only user actions notify the host. Group-linked faders maintain independent
// gestures until the mouse is released, even if the Program changes mid-drag.
bool automating[Piano::automationCount]{};
void automate(int index, int value, bool continuous = false) {
    auto *parameter = p.automation[index];
    if (parameter->target.load() == value)
        return;
    if (index < Piano::morphParam || index >= Piano::barParam)
        rememberControl(index);
    const bool opening = !automating[index];
    if (opening)
        parameter->beginChangeGesture();
    parameter->setValueNotifyingHost(parameter->encode(value));
    if (opening && !continuous)
        parameter->endChangeGesture();
    else
        automating[index] = true;
}
void finishAutomation() {
    for (int i = 0; i < Piano::automationCount; ++i)
        if (automating[i]) {
            p.automation[i]->endChangeGesture();
            automating[i] = false;
        }
}
ProgramPanel snapshotPanel() {
    auto x = p.artistPanel();
    x.drive = (uint8)p.drive.load();
    x.rotary = (uint8)p.rotary.load();
    for (int i = 0; i < 9; i++)
        x.bars[i] = (uint8)p.bars[i].load();
    for (int i = 0; i < 7; i++)
        x.levels[i] = (uint8)p.level(i).load();
    for (int i = 0; i < 2; i++)
        x.masks[i] = (uint8)p.layers[i].load();
    return x;
}
int generation = 0, revision = 0;
bool pending = false, recorded = false;
String flashTop, flashMid, flashBottom;
double flashUntil = 0;
static constexpr int layerBits[] = {198 * 8, 210 * 8, 363 * 8, 68 * 8, 99 * 8, 414 * 8, 465 * 8};
static constexpr int levelsAt[] = {1486, 1517, 2666, 406, 437, 2697, 2728};
static constexpr const char *partName[] = {"Piano A", "Piano B", "Synth A", "Organ A",
                                           "Organ B", "Synth B", "Synth C"};
enum class PanelTransfer { idle, copy, paste };
PanelTransfer panelTransfer = PanelTransfer::idle;
struct LayerClipboard {
    EditState body;
    int source = -1;
    bool valid = false;
};
LayerClipboard layerClipboard;
static int layerSection(int ui) { return isSyn(ui) ? 2 : ui < 2 ? 1 : 0; }
static int layerRange(int ui) { return isSyn(ui) ? 369 : ui < 2 ? 65 : 229; }
static int transferRead(const EditState &s, int bit, int width = 1) {
    int value = 0;
    for (int i = 0; i < width; ++i)
        value = (value << 1) | ((s.io.delta[(bit + i) / 8] >> (7 - (bit + i) % 8)) & 1);
    return value;
}
void captureLayerTransfer(int source) {
    layerClipboard = {};
    layerClipboard.source = source;
    layerClipboard.valid = true;
    for (int bit = 0; bit < 824 * 8; ++bit)
        if (editRead(bit, 1))
            layerClipboard.body.set(bit, 1, 1);
    layerClipboard.body.paths[source] = edit.paths[source];
    layerClipboard.body.io.pianos[source] = edit.io.pianos[source < 2 ? source : 0];
}
bool pasteLayerTransfer(int target) {
    if (!layerClipboard.valid || layerClipboard.source < 0 ||
        layerSection(layerClipboard.source) != layerSection(target))
        return false;
    const int source = layerClipboard.source;
    if (source == target)
        return true;
    remember();
    const int width = layerRange(target);
    for (int i = 0; i < width; ++i)
        edit.set(layerBits[target] + i, 1, transferRead(layerClipboard.body, layerBits[source] + i));
    for (int i = 0; i < 31; ++i)
        edit.set(levelsAt[target] + i, 1, transferRead(layerClipboard.body, levelsAt[source] + i));
    if (isSyn(target)) {
        const int from = partBus[source] - 3, to = partBus[target] - 3;
        for (int i = 0; i < 348; ++i)
            edit.set((516 + 48 * to) * 8 + i, 1,
                     transferRead(layerClipboard.body, (516 + 48 * from) * 8 + i));
        for (int i = 0; i < 31; ++i)
            edit.set(2759 + 31 * to + i, 1,
                     transferRead(layerClipboard.body, 2759 + 31 * from + i));
    }
    edit.paths[target] = layerClipboard.body.paths[source];
    if (target < 2)
        edit.io.pianos[target] = layerClipboard.body.io.pianos[source];
    rememberControl(Piano::levelParam + target);
    rememberLayer(p.scene.load());
    p.level(target).store(p.level(source).load());
    p.layers[p.scene.load()].fetch_or(1 << target);
    edit.io.force |= 1 << target;
    focusLayer(target);
    panelTransfer = PanelTransfer::idle;
    flash("PASTE LAYER", partName[target], String("From ") + partName[source]);
    return true;
}
static bool isSyn(int i) {
    return i == 2 || i >= 5;
}
static int sectionMask(int ui) {
    return isSyn(ui) ? 100 : ui < 2 ? 3 : 24;
}
int selected(int ui) const {
    return isSyn(ui) ? (synLayer ? synLayer + 4 : 2) : ui < 2 ? pnoLayer : 3 + orgLayer;
}
void focusLayer(int ui) {
    focused = ui;
    if (p.solo >= 0)
        p.solo = ui;
    if (isSyn(ui))
        synLayer = ui == 2 ? 0 : ui - 4;
    else if (ui < 2)
        pnoLayer = ui;
    else
        orgLayer = ui - 3;
    publishFocus();
}
void flash(String title, String value, String detail = {}) {
    flashTop = title;
    flashMid = value;
    flashBottom = detail;
    flashUntil = Time::getMillisecondCounterHiRes() + 1580;
    repaint();
}
void displayOLED(Graphics &g, bool synth, String top, String mid, String bottom) {
    Graphics::ScopedSaveState state(g);
    int w = synth ? 294 : 277;
    g.addTransform(AffineTransform::translation(synth ? 3677.f : 2865.f, synth ? 334.f : 518.f));
    g.reduceClipRegion(0, 0, w, 143);
    g.fillAll(Colour(0xff050c10));
    float width = w - 16.f;
    for (auto s : {&top, &mid, &bottom})
        if (s->length() > 24)
            *s = s->substring(0, 22) + "..";
    label(g, {8, 4, width, 35}, top, 27, 0xffacd4eb, Justification::centredLeft);
    g.setColour(Colour(0xff88b3cd));
    g.fillRect(8, 41, w - 16, 2);
    label(g, {8, 45, width, 53}, mid, 37, 0xffebf6ff, Justification::centredLeft);
    label(g, {8, 100, width, 38}, bottom, 25, 0xffb6d8ef, Justification::centredLeft);
}
int editVersion() const {
    return (int)edit.io.version;
}
int editRead(int bit, int width) const {
    if (bit < 0 || width > 30 || bit + width > 824 * 8)
        return 0;
    int v = 0;
    for (int i = bit; i < bit + width; ++i)
        v = 2 * v + (((edit.io.base[i / 8] ^ edit.io.delta[i / 8]) >> (7 - i % 8)) & 1);
    return v;
}
void remember() {
    auto &step = beginEdit();
    if (!step.program) {
        step.program = std::make_unique<EditState>(edit);
        step.pianoGroup = fxPianoGroup;
        step.synthGroup = fxSynthGroup;
    }
    pending = true;
}
void writeField(int bit, int width, int value) {
    if (bit < 0 || width > 30 || bit + width > 824 * 8 || editRead(bit, width) == value)
        return;
    remember();
    edit.set(bit, width, value);
}
void editWrite(int bit, int width, int value) {
    writeField(bit, width, value);
    if (!sectionEdit)
        return;
    // Link changes in a section without overwriting sample IDs.
    for (auto range :
         {std::array<int, 4>{68, 31, 2, 229}, {198, 12, 2, 65}, {363, 51, 3, 369}, {516, 48, 3, 384}}) {
        int pos = bit - range[0] * 8, stride = range[1] * 8;
        if (pos < 0 || pos >= stride * range[2] || pos % stride + width > range[3])
            continue;
        if ((range[0] == 198 && pos % stride >= 10 && pos % stride < 52) ||
            (range[0] == 363 && pos % stride < 50))
            return;
        for (int j = 0; j < range[2]; ++j)
            writeField(range[0] * 8 + pos % stride + j * stride, width, value);
    }
}
void commitPatch() {
    publishFocus();
    if (pending) {
        pending = false;
        if (!p.sendEdit(edit, generation))
            revision = -1;
    }
    repaint();
}
void undoPatch(bool redo = false) {
    const char *title = redo ? "REDO" : "UNDO";
    if (redo ? !canRedo() : !canUndo())
        return flash(title, "No parameter edits");
    recorded = false;
    auto &step = history[redo ? historyCursor++ : --historyCursor];
    if (step.program) {
        const int previousFast = editRead(515, 1);
        std::swap(edit, *step.program);
        std::swap(fxPianoGroup, step.pianoGroup);
        std::swap(fxSynthGroup, step.synthGroup);
        if (editRead(515, 1) != previousFast)
            p.bypassFast = editRead(515, 1) != 0;
        pending = true;
    }
    for (int i = 0; i < 2; ++i)
        if (auto &v = step.layers[i])
            v = p.layers[i].exchange(*v);
    for (int i = 0; i < Piano::automationCount; ++i)
        if (auto &v = step.controls[i]) {
            auto *param = p.automation[i];
            int current = param->target.load();
            param->beginChangeGesture();
            param->setValueNotifyingHost(param->encode(*v));
            param->endChangeGesture();
            v = current;
        }
    for (int i = 0; i < 6; ++i)
        if (auto &v = step.macros[i]) {
            auto *q = p.knobs[i];
            float current = q->get();
            q->beginChangeGesture();
            q->setValueNotifyingHost(*v);
            q->endChangeGesture();
            v = current;
        }
    publishFocus();
    flash(title, "Parameter edits");
}
bool syncEditor() {
    if (revision == p.revision && generation == p.generation)
        return readMidiFocus();
    int previousGeneration = generation;
    if (!p.readEdit(edit, revision, generation))
        return false;
    if (previousGeneration != generation) {
        zoneDrag = -1;
        mixHover = -1;
        for (float &value : mixPeak)
            value = 0;
        history.clear();
        historyCursor = 0;
        recorded = pending = shifted = latch = false;
        flashTop.clear();
        orgLayer = synLayer = pnoLayer = 0;
        if (activeId == 234)
            p.stick = 8192;
        activeId = -1;
        slider = -1;
        programDial = ProgramDial::select;
        fxPianoGroup = fxSynthGroup = false;
        fxTapBus = -1;
        int mask = p.layers[p.scene.load()].load();
        focused = 0;
        for (int i = 6; i >= 0; --i)
            if (mask & (1 << i))
                focusLayer(i);
        resetSynthUI();
        resetSections();
        resetProgramUI();
    } else if (p.currentPreset().startsWith("Edit failed")) {
        resetSections();
        int mask = 0;
        auto current = p.artistPanel();
        for (int i = 0; i < 7; i++)
            if (current.kinds[i])
                mask |= 1 << i;
        for (auto &s : p.layers)
            s.fetch_and(mask);
        flash("EDIT NOT APPLIED", "Check layer source", "Previous sound kept");
    }
    readMidiFocus();
    return true;
}
int barRead(int j) const {
    return orgLayer ? jmin(8, editRead(99 * 8 + 32 + j * 19, 4)) : p.bars[j].load();
}
void barWrite(int j, int v) {
    editWrite(organBits(orgLayer) + 32 + j * 19, 4, v);
    if (!orgLayer || sectionEdit)
        automate(Piano::barParam + j, v, slider == 11 + j);
}
File pianoFile(int ui) const {
    String s = edit.paths[ui].isEmpty() ? String::fromUTF8(edit.io.names[ui]) : edit.paths[ui];
    return File::isAbsolutePath(s) ? File(s) : File{};
}
String soundName(int ui) const {
    if (isSyn(ui) && editRead(layerBits[ui] + 80, 1))
        return "Extern";
    auto kind = p.artistPanel().kinds[ui];
    if (ui == 3 || ui == 4)
        return kindName(1 + editRead(layerBits[ui] + 9, 3));
    if (!isSyn(ui) || !editRead(layerBits[ui], 1)) {
        String name = pianoFile(ui).getFileNameWithoutExtension();
        if (name.isNotEmpty()) {
            if (name.contains(" - "))
                name = name.fromFirstOccurrenceOf(" - ", false, false);
            if (ui < 2 && edit.io.pianos[ui].kind == 4)
                name = "Clav " + String::charToString('A' + editRead(layerBits[ui] + 18, 2)) + " / " + name;
            return name;
        }
        if (kind == 7 || kind == 8)
            return kind == 7 ? "Drawbar Tine" : "Drawbar Pad";
    }
    return kindName(kind);
}
void chooseSound(int ui, File file, bool backwards = false) {
    if (!p.programReady() || generation != p.generation || !file.existsAsFile())
        return;
    auto pianoFileBefore = pianoFile(ui);
    remember();
    edit.paths[ui] = file.getFullPathName();
    if (isSyn(ui)) {
        if (editRead(layerBits[ui], 1) || synUI() != ui || synPage != 190)
            resetSynthUI();
        writeField(layerBits[ui], 1, 0);
        writeField(layerBits[ui] + 80, 1, 0);
    } else {
        const int kind = pianoKindOf(file);
        if (kind >= 0)
            writeField(layerBits[ui] + 10, 3, pianoType(kind));
        if (pianoFileBefore != file)
            writeField(layerBits[ui] + 18, 2, kind == 4 && backwards ? 3 : 0);
        edit.io.pianos[ui] = {};
        if (kind == 4)
            edit.io.pianos[ui].kind = 4;
    }
    if (!p.artistPanel().kinds[ui] && !p.level(ui)) {
        rememberControl(Piano::levelParam + ui);
        p.level(ui) = 70;
    }
    rememberLayer(p.scene.load());
    edit.io.force |= 1 << ui;
    p.layers[p.scene.load()].fetch_or(1 << ui);
    focusLayer(ui);
    flash(partName[ui], soundName(ui), "Local Library");
    commitPatch();
}
Array<File> localPianos;
void scanPianos() {
    auto root = p.library(0);
    if (localPianos.isEmpty() && root != File{} && root.isDirectory()) {
        localPianos = root.findChildFiles(File::findFiles, true, "*.npno");
        localPianos.sort();
    }
}
void cycleSound(int ui, int delta) {
    if (!delta)
        return flash(partName[ui], soundName(ui), "Turn to browse");
    scanPianos();
    if (localPianos.isEmpty())
        return flash("PIANO", "No local files", "Shift for list");
    int i = localPianos.indexOf(pianoFile(ui)), n = localPianos.size();
    if (i < 0)
        i = delta > 0 ? -1 : 0;
    chooseSound(ui, localPianos[((i + delta) % n + n) % n], delta < 0);
}
void cyclePianoType(int ui) {
    int type = editRead(layerBits[ui] + 10, 3);
    scanPianos();
    if (localPianos.isEmpty())
        return flash("PIANO", "No local files", "Shift for list");
    for (int n = 1; n <= 6; n++)
        for (auto &file : localPianos)
            if (pianoTypeOf(file) == (type + n) % 6)
                return chooseSound(ui, file);
}
template <class Action> void panelMenu(PopupMenu &menu, Action action) {
    menu.showMenuAsync(PopupMenu::Options().withParentComponent(this),
                       [self = Component::SafePointer<Face>(this), gen = generation, action](int id) {
                           if (!id || !self || !self->p.programReady() || gen != self->p.generation)
                               return;
                           self->recorded = false;
                           action(id);
                           self->commitPatch();
                       });
}
void pickSound(int ui) {
    if (p.programReady())
        libraryView.open(isSyn(ui) ? Library::samples : ui < 2 ? Library::pianos : Library::organ, ui);
}
void octave(int ui, int delta) {
    int b = layerBits[ui] + (isSyn(ui) ? 54 : 4);
    int n = ((editRead(b, 4) + 8) % 16) - 8;
    int range = editRead(40, 1) ? 3 : 1;
    n = jlimit(-range, range, n + delta);
    editWrite(b, 4, n & 15);
    flash(partName[ui], "Octave   " + String(n));
}
void splitMenu() {
    PopupMenu menu;
    for (int j = 0; j < 3; ++j) {
        PopupMenu m;
        int bit = 44 + j * 4;
        m.addItem(10 + j, "Off", true, !editRead(41 + j, 1));
        for (int i = 0; i < 11; i++) {
            bool ok = true;
            for (int k = 0; k < 3; k++)
                if (k != j && editRead(41 + k, 1))
                    ok &= k < j ? i > editRead(44 + k * 4, 4) : i < editRead(44 + k * 4, 4);
            m.addItem(100 + j * 20 + i, splitName(1 + i), ok, editRead(41 + j, 1) && editRead(bit, 4) == i);
        }
        m.addSectionHeader("Crossfade");
        for (int i = 0; i < 3; i++)
            m.addItem(200 + j * 3 + i,
                      i == 0   ? "Off"
                      : i == 1 ? "6 semitones"
                               : "12 semitones",
                      true, editRead(56 + j * 2, 2) == i);
        menu.addSubMenu(String(j == 0   ? "Low"
                               : j == 1 ? "Mid"
                                        : "High") +
                            "    " +
                            (editRead(41 + j, 1) ? splitName(jmin(11, 1 + editRead(bit, 4))) : "Off"),
                        m);
    }
    panelMenu(menu, [this](int id) {
        if (id >= 200)
            editWrite(56 + 2 * ((id - 200) / 3), 2, (id - 200) % 3);
        else if (id >= 100) {
            int j = (id - 100) / 20;
            editWrite(41 + j, 1, 1);
            editWrite(44 + j * 4, 4, (id - 100) % 20);
        } else
            editWrite(41 + id - 10, 1, 0);
        editWrite(40, 1, editRead(41, 3) != 0);
        flash("SPLIT", "Zones updated", "Shift + Octave");
    });
}
void zoneMenu(int ui) {
    if (!editRead(40, 1))
        return splitMenu();
    int mask = editRead(41, 3), bit = layerBits[ui] + (isSyn(ui) ? 50 : 0);
    PopupMenu m;
    m.addSectionHeader(String(partName[ui]) + "   /   " + artistSplits());
    auto add = [&](int code, String s) { m.addItem(1 + code, s, true, editRead(bit, 4) == code); };
    if (mask == 7) {
        const char *items[] = {"1", "2", "1-2", "2-3", "1-3", "All", "2-4", "2-3", "3-4", "3", "4"};
        for (int j : {0, 1, 9, 10, 2, 3, 8, 4, 6, 5})
            add(j, items[j]);
    } else {
        add(0, "Lower");
        if (mask == 3 || mask == 5 || mask == 6) {
            add(1, "Middle");
            add(2, "Lower + Middle");
            add(6, "Middle + Upper");
        }
        add(10, "Upper");
        add(5, "All");
    }
    panelMenu(m, [this, ui, bit](int id) {
        editWrite(bit, 4, id - 1);
        flash(partName[ui], "Zone updated", artistSplits());
    });
}
