// Included inside Face. Program controls, Stage 4 manual pp. 38-44.
int assignMorph = -1;
static constexpr const char *morphSources[] = {"Wheel", "Aftertouch", "Ctrl Pedal"};
enum class MorphTransfer { idle, copy, paste };
MorphTransfer morphTransfer = MorphTransfer::idle;
struct MorphSnapshot {
    std::vector<uint8> fields;
    bool rotary = false;
    int source = -1;
};
MorphSnapshot copiedMorph;
bool sectionEdit = false;
enum class ProgramDial { select, clock, transpose, system, outputs, pedals };
ProgramDial programDial = ProgramDial::select;
int programView = 1, numberPage = -1, taps = 0;
bool numberMode = false, showSource = false;
double firstTap = 0., lastTap = 0.;
using ProgramSnapshot = Piano::ProgramSnapshot;
ProgramSnapshot copiedProgram;
std::atomic<int> &liveSlot = p.liveSlot;

#include "stage_banks.h"
void exitProgramUI() {
    if (bankMode == BankMode::store)
        p.stopPreview();
    bankMode = BankMode::idle;
    p.solo = -1;
    lockedSource = assignMorph = numberPage = -1;
    morphTransfer = MorphTransfer::idle;
    sectionEdit = false;
    programDial = ProgramDial::select;
    taps = 0;
}
void resetProgramUI() {
    exitProgramUI();
    flashTop.clear();
    showSource = false;
    locateProgram();
}
void captureProgram(ProgramSnapshot &s) {
    s = p.captureProgram();
}
void recallProgram(const ProgramSnapshot &s) {
    if (!s.data.getSize())
        return flash("PROGRAM", "Empty");
    presetResult(p.recallProgram(s));
}
void storeLive(int slot, const ProgramSnapshot &s) {
    if (isPositiveAndBelow(slot, 8))
        presetResult(p.recallProgram(s, slot));
}
void selectLive(int slot) {
    if (liveSlot == slot)
        return;
    auto result = p.selectLive(slot);
    if (result.failed())
        return presetResult(result);
    if (slot >= 0)
        p.localProgram(bankCapacity + slot);
    else if (p.bankHint >= 0)
        p.localProgram(p.bankHint.load());
    if (slot >= 0 && p.programReady())
        flash("LIVE  " + String(slot + 1), p.liveName(slot), "Auto save");
}
// Traverse the same destinations for copy, paste, clear and source lights.
// Include inactive layers and preserve the 7 fine bits of Delay Tempo.
template <class Visitor> static void visitMorphFields(int src, Visitor visit) {
    auto field = [&](int bit) { visit(bit + src * 8, 8, 127); };
    for (int bit : levelsAt)
        field(bit + 7);
    for (int base : {68, 99})
        for (int bar = 0; bar < 9; ++bar)
            visit(base * 8 + 36 + bar * 19 + src * 5, 5, 8);
    for (int base : {363, 414, 465})
        for (int bit : {139, 174, 307, 338})
            field(base * 8 + bit);
    for (int base : {516, 564, 612})
        for (int bit : {24, 91, 132, 163, 220, 251, 286})
            field(base * 8 + bit);
    for (int base : fxBytes)
        for (int bit : {9, 40, 76, 107, 164, 195, 248, 300, 335, 371})
            field(base * 8 + bit);
}
bool hasMorphSource(int src) const {
    bool used = (edit.organOptions & (8 << src)) != 0;
    visitMorphFields(src, [&](int bit, int width, int neutral) {
        used = used || editRead(bit, width) != neutral;
    });
    return used;
}
void copyMorphSource(int src) {
    copiedMorph.fields.clear();
    visitMorphFields(src, [&](int bit, int width, int) {
        copiedMorph.fields.push_back((uint8)editRead(bit, width));
    });
    copiedMorph.rotary = (edit.organOptions & (8 << src)) != 0;
    copiedMorph.source = src;
}
void replaceMorphSource(int src, const MorphSnapshot *snapshot) {
    // Write exactly one source, even with Section Edit or FX Group active.
    // Destructive operations share one undo record and never touch base values.
    size_t index = 0;
    visitMorphFields(src, [&](int bit, int width, int neutral) {
        writeField(bit, width, snapshot ? snapshot->fields[index++] : neutral);
    });
    int mask = 8 << src;
    if (((edit.organOptions & mask) != 0) != (snapshot && snapshot->rotary)) {
        remember();
        edit.organOptions ^= mask;
    }
}
int transposeAmount() const {
    return (editRead(63, 4) ^ 8) - 8;
}
int programTempo() const {
    int pedal = p.pedalBpm.load();
    return pedal ? pedal : 30 + editRead(67, 8);
}
void setProgramTempo(int bpm) {
    if (int previous = p.pedalBpm.exchange(0)) {
        edit.set(67, 8, previous - 30);
        remember();
    }
    editWrite(67, 8, jlimit(30, 240, bpm) - 30);
}
void nextKbs() {
    flashTop.clear();
    editWrite(75, 2, (editRead(75, 2) + 1) % 3);
}
void tapProgramClock() {
    double now = Time::getMillisecondCounterHiRes();
    if (taps == 0 || now - lastTap > 2100. || now - lastTap < 180.) {
        firstTap = now;
        taps = 0;
    }
    lastTap = now;
    programDial = ProgramDial::clock;
    flashTop.clear();
    if (++taps >= 4)
        setProgramTempo(roundToInt(60000. * (taps - 1) / (now - firstTap)));
}
void turnProgramDial(int delta) {
    if (shifted && delta == 0)
        return useToolbar(5);
    if (programDial == ProgramDial::clock) {
        if (delta) {
            flashTop.clear();
            taps = 0;
            setProgramTempo(programTempo() + delta);
        }
    } else if (programDial == ProgramDial::transpose) {
        if (delta) {
            flashTop.clear();
            editWrite(62, 1, 1);
            editWrite(63, 4, jlimit(-6, 6, transposeAmount() + delta) & 15);
        }
    } else if (delta)
        navigateProgram(141, delta);
    else
        flash("PROGRAM", p.currentPreset(), "Shift + dial for list");
}

void initFocusedLayer() {
    // Preserve source references and routing. A full factory preset reset
    // would require different sample files that may not be installed.
    assignMorph = -1;
    sectionEdit = false;
    if (focused == 3 || focused == 4) {
        int base = organBits(orgLayer);
        editWrite(base + 9, 3, 0);
        for (int j = 0; j < 9; ++j)
            barWrite(j, j < 3 ? 8 : 0);
        editWrite(base + 224, 5, 0);
    } else if (focused < 2) {
        remember();
        fxPianoGroup = false;
        publishFocus();
        int base = (198 + pnoLayer * 12) * 8;
        editWrite(base + 52, 9, 0);
        editWrite(base + 62, 3, 0);
    } else {
        synInit(true);
    }
    for (int bit : fxSwitches)
        if (!fxGlobal(bit))
            editWrite(8 * fxBytes[fxBus()] + bit, 1, 0);
    flash("LAYER INIT", soundName(focused), isSyn(focused) ? "Default waveform" : "Source retained");
}

void programAction(int id, int delta) {
    if (id >= 138 && id <= 140 && !delta && (bankMode == BankMode::idle || bankMode == BankMode::store))
        return openLayerLibrary(id - 138, shifted, bankMode == BankMode::store);
    if (programDial == ProgramDial::pedals) {
        if ((id >= 141 && id <= 143) || (id >= 146 && id <= 153 && !shifted))
            return pedalAction(id, delta);
        programDial = ProgramDial::select;
    }
    if (bankMode != BankMode::idle)
        return bankAction(id, delta);
    if (programDial == ProgramDial::outputs) {
        if ((id >= 141 && id <= 143) || (id >= 146 && id <= 153 && !shifted))
            return outputAction(id, delta);
        programDial = ProgramDial::select;
    }
    if (programDial == ProgramDial::system) {
        if ((id >= 141 && id <= 143) || (id >= 146 && id <= 153 && !shifted))
            return systemAction(id, delta);
        programDial = ProgramDial::select;
    }
    if (id == 141)
        return turnProgramDial(delta);
    if (delta || id < 131 || id > 157)
        return;
    if (id == 146 && programDial == ProgramDial::clock && !shifted)
        return nextKbs();
    if (id != 135 && id != 136)
        programDial = ProgramDial::select;
    if (id < 146 || id > 153)
        numberPage = -1;
    if (id <= 133) {
        int src = id - 131;
        lockedSource = -1;
        auto action = morphTransfer;
        morphTransfer = MorphTransfer::idle;
        if (action == MorphTransfer::copy) {
            panelTransfer = PanelTransfer::idle;
            copyMorphSource(src);
            return flash("COPY MORPH", morphSources[src], "Shift + Mon/Copy");
        }
        if (action == MorphTransfer::paste && copiedMorph.source >= 0) {
            panelTransfer = PanelTransfer::idle;
            replaceMorphSource(src, &copiedMorph);
            return flash("PASTE MORPH", morphSources[src], String("From ") + morphSources[copiedMorph.source]);
        }
        if (shifted) {
            assignMorph = -1;
            replaceMorphSource(src, nullptr);
            return flash("CLEAR MORPH", morphSources[src], "All layers");
        }
        assignMorph = src == assignMorph ? -1 : src;
        return flash("MORPH ASSIGN", morphSources[src], assignMorph < 0 ? "Off" : "Move a control");
    }
    if (id >= 146 && id <= 153) {
        if (shifted) {
            constexpr const char *menus[] = {"System", "Sound", "Organize", "Aux KB",
                                             "Output", "Pedal", "MIDI",     "Extern"};
            if (id == 146)
                return systemMenu();
            if (id == 151)
                return pedalMenu();
            if (id == 147)
                return openSettings(soundTab);
            if (id == 148)
                return beginBankMode(BankMode::organize);
            if (id == 150)
                return outputMenu();
            if (id == 149)
                return auxMenu();
            if (id == 152)
                return midiMenu();
            if (id == 153)
                return externMenu();
            return flash(menus[id - 146], "Hardware menu", "Unavailable");
        }
        return navigateProgram(id, 0);
    }
    switch (id) {
    case 134:
        if (shifted)
            return splitMenu();
        editWrite(40, 1, !editRead(40, 1));
        if (editRead(40, 1) && !editRead(41, 3)) {
            editWrite(42, 1, 1);
            editWrite(48, 4, 4);
        }
        return flash("KEYBOARD SPLIT", editRead(40, 1) ? "On" : "Off", "Shift + Split to set");
    case 135:
        if (shifted) {
            remember();
            edit.pedalTap = !edit.pedalTap;
            programDial = ProgramDial::clock;
            taps = 0;
            flashTop.clear();
            return;
        }
        return tapProgramClock();
    case 136:
        if (shifted) {
            p.panic = true;
            programDial = ProgramDial::select;
            return flash("PANIC", "All notes off");
        }
        editWrite(62, 1, !editRead(62, 1));
        programDial = ProgramDial::transpose;
        flashTop.clear();
        return;
    case 137:
        if (shifted)
            return storeAsDialog();
        return beginBankMode(BankMode::store);
    case 142:
    case 143:
        return navigateProgram(id, 0);
    case 144:
        if (shifted) {
            numberMode = !numberMode;
            return flash("NUM PAD", numberMode ? "On" : "Off",
                         numberMode ? "Page then program" : "Page mode");
        }
        return selectLive(liveSlot < 0 ? 0 : -1);
    case 145:
        if (shifted) {
            remember();
            edit.scenePedal = !edit.scenePedal;
            return flash("SCENE PEDAL", edit.scenePedal ? "Toggle On" : "Off", "Panel Assigned");
        }
        toggleScene();
        return flash("LAYER SCENE", p.scene ? "II" : "I");
    case 154:
        if (shifted) {
            showSource = !showSource;
            return flash(showSource ? "SOUND SOURCE" : "PROGRAM NAME",
                         showSource ? soundName(focused) : p.currentPreset());
        }
        programView = (programView + 1) % 4;
        flashTop.clear();
        return;
    case 155:
        if (shifted)
            return undoPatch();
        p.solo = p.solo.load() >= 0 ? -1 : focused;
        return flash("SOLO", p.solo.load() < 0 ? String("Off") : soundName(focused));
    case 156:
        if (shifted)
            return initFocusedLayer();
        sectionEdit = !sectionEdit;
        return flash("SECTION EDIT", sectionEdit ? "On" : "Off", "All layers in section");
    case 157:
        assignMorph = -1;
        if (shifted && copiedMorph.source >= 0) {
            morphTransfer = MorphTransfer::paste;
            panelTransfer = PanelTransfer::paste;
            return flash("PASTE", morphSources[copiedMorph.source], "Select target");
        }
        if (shifted)
            return recallProgram(copiedProgram);
        // One pointer cannot hold two buttons. A following source button
        // changes the clipboard from the current Program to that Morph.
        copiedMorph.source = -1;
        panelTransfer = PanelTransfer::copy;
        captureProgram(copiedProgram);
        morphTransfer = MorphTransfer::copy;
        return flash("COPY PROGRAM", copiedProgram.name, "Or select Morph source");
    }
}

void paintProgram(Graphics &g) {
    static constexpr const char *layers[] = {"Pno A", "Pno B", "Syn A", "Org A", "Org B", "Syn B", "Syn C"};
    int current = bankMode != BankMode::idle ? bankCursor % 8 : liveSlot >= 0 ? liveSlot.load() : bankSlot % 8;
    if (programDial == ProgramDial::outputs)
        current = outPage == 0 || (outPage == 1 && !p.output.perProgram) ? -1 : outField;
    if (programDial == ProgramDial::pedals)
        current = pedalField < 8 ? pedalField : -1;
    if (current >= 0)
        led(g, centres[146 + current][0], centres[146 + current][1] - 37, red);
    if (bankMode != BankMode::idle ? storeToLive : liveSlot >= 0)
        led(g, 2722, 711, red);
    if (bankMode == BankMode::store && meterBright)
        led(g, 2730, 411, red);
    if (edit.pedalTap)
        led(g, 3101, 377, red);
    if (numberMode)
        led(g, 2727, 785, red);
    if (p.scene)
        led(g, 2727, 815, red);
    if (sectionEdit)
        led(g, 3205, 595, red);
    if (p.solo.load() >= 0)
        led(g, 3212, 493, red);
    if (editRead(62, 1))
        led(g, 3205, 303, red);
    const auto clockState = p.clockInfo.load();
    if ((clockState & (1u << 18)) || (taps && Time::getMillisecondCounterHiRes() - lastTap < 160.))
        led(g, 3099, 303, red);
    for (int src = 0; src < 3; ++src)
        if (assignMorph == src || hasMorphSource(src))
            led(g, centres[131 + src][0] - 29, 304, assignMorph == src ? red : green);
    if (morphTransfer != MorphTransfer::idle && flashTop.isEmpty())
        return displayOLED(g, false, morphTransfer == MorphTransfer::copy ? "COPY MORPH" : "PASTE MORPH",
                           morphTransfer == MorphTransfer::copy ? "Select source" : "Select target",
                           "Wheel / A.T. / Ctrl Ped");
    if (flashTop.isNotEmpty())
        return displayOLED(g, false, flashTop, flashMid, flashBottom);
    if (bankMode != BankMode::idle)
        return paintBankMode(g);
    if (programDial == ProgramDial::outputs)
        return paintOutputs(g);
    if (programDial == ProgramDial::pedals)
        return paintPedals(g);
    if (programDial == ProgramDial::system)
        return paintSystem(g);
    if (programDial == ProgramDial::clock) {
        static const char *kbs[] = {"Off", "Soft", "On", "Off"};
        int source = (clockState >> 16) & 3;
        String title = source ? "MST CLK   EXTERNAL" : "MASTER CLOCK";
        String speed = source ? String(source == 1 ? "Host " : "MIDI ") +
                                    String((clockState & 65535) / 10., 1)
                              : String(programTempo());
        if (!source && taps > 0 && taps < 4)
            title += "   Tap " + String(taps) + "/4";
        return displayOLED(g, false, title, speed + " BPM",
                           "1 KBS " + String(kbs[editRead(75, 2)]) +
                               (edit.pedalTap ? "  Ped Tap On" : "  Ped Tap Off"));
    }
    if (programDial == ProgramDial::transpose) {
        int n = transposeAmount();
        String amount = n > 0 ? "+" + String(n) : String(n);
        return displayOLED(g, false, editRead(62, 1) ? "TRANSPOSE" : "TRANSPOSE   OFF", amount + " st",
                           "Turn dial    Shift exit");
    }
    if (numberPage >= 0)
        return displayOLED(g, false, "NUM PAD", String(numberPage + 1) + " _", "Select program 1-8");
    String title = programAddress() + (p.scene ? "      II" : "      I");
    if (p.solo.load() >= 0)
        title += "   SOLO";
    String name = showSource ? soundName(focused) : p.currentPreset();
    if (programView == 0)
        return displayOLED(g, false, title, name, {});
    Graphics::ScopedSaveState state(g);
    g.addTransform(AffineTransform::translation(2865, 518));
    g.reduceClipRegion(0, 0, 277, 143);
    constexpr int ink = 0xff03080b, light = 0xffc8e7f9;
    g.fillAll(Colour((uint32)ink));
    auto line = [&](float x, float y, float w, float h, String text, bool lit = false) {
        if (lit) {
            g.setColour(Colour((uint32)light));
            g.fillRect(x, y, w, h);
        }
        label(g, {x + 3, y, w - 6, h}, text, h * .96f, lit ? ink : light, Justification::centredLeft);
    };
    if (programView == 3) {
        line(4, 2, 268, 25, title);
        for (int i = 0; i < 8; ++i) {
            String text = "-";
            if (liveSlot >= 0) {
                text = i == liveSlot ? name : p.liveName(i);
                if (text.isEmpty())
                    text = "-";
            } else if (bankSlot >= 0) {
                auto n = bankName(bankSlot / 8 * 8 + i);
                if (n.isNotEmpty())
                    text = n;
            }
            line(4.f + 135 * (i / 4), 31.f + 27 * (i % 4), 132, 25,
                 String(i + 1) + " " + text.substring(0, 12), current == i);
        }
        return;
    }
    line(4, 0, 268, 27, title);
    line(4, 26, 268, 31, name);
    g.setColour(Colour((uint32)light));
    g.fillRect(9, 58, 259, 2);
    int mask = p.layers[p.scene.load()].load();
    if (programView == 1) {
        int row = 0;
        for (int ui : {3 + orgLayer, pnoLayer, synUI()}) {
            String text = String(layers[ui]) + "  " + soundName(ui);
            line(4, 63.f + 26 * row++, 268, 25, ((mask >> ui) & 1 ? "+ " : "- ") + text, ui == focused);
        }
    } else {
        for (int row = 0; row < 3; ++row) {
            line(5, 64.f + 26 * row, 76, 24, row == 0 ? "ORG" : row == 1 ? "PNO" : "SYN");
            for (int col = 0; col < (row == 2 ? 3 : 2); ++col) {
                int ui = row == 0 ? col + 3 : row == 1 ? col : col == 0 ? 2 : 4 + col;
                String text = String::charToString('A' + col);
                text += mask & (1 << ui) ? " " + String(p.level(ui).load()) : " -";
                line(81.f + 64 * col, 64.f + 26 * row, 61, 24, text, ui == focused);
            }
        }
    }
}
