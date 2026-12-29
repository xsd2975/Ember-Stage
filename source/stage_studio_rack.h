rect({0, 0, 192, 450}, 0xff242628);
rect({0, 0, 192, 44}, 0xff191b1c);
button({6, 8, 70, 28}, "Program", SK::page, stProgramEdit, stPage == stProgramEdit, accent);
text({76, 0, 40, 44}, "Scene", 14, stSub);
for (int i = 0; i < 2; ++i)
    button(stCell({120, 8, 60, 28}, i, 2, 4), i ? "B" : "A", SK::action, 500 + i, p.scene == i, stText);
for (int j = 0; j < 7; ++j) {
    int i = studioLayers[j];
    auto b = stLayerRow(j);
    float y = b.getY();
    bool hot = hit(b, SK::layer, i), on = (p.layers[p.scene.load()] & (1 << i)) != 0;
    auto col = studioColour(i);
    rect(b, layer == i ? 0xff36383a : hot ? 0xff2b2d2e : 0xff222426);
    rect(b.withHeight(1).reduced(12, 0), (j == 2 || j == 4) ? 0xff484a4b : 0xff303234);
    if (layer == i)
        rect(b.withWidth(3), col);
    power({6, y + 2, 32, 30}, switches[i], col);
    text({42, y + 2, 100, 30}, studioCaption(SK::track, faders[i], partName[i]), 17,
         on || layer == i || studioHot(SK::track, faders[i]) ? stText : stDim, left, layer == i);
    button({152, y + 5, 28, 24}, "S", SK::solo, i, p.solo == i, stGold);
    track({20, y + 31, 152, 22}, faders[i], on ? col : 0xff535556);
}
const auto firstMod = stModule(0), midMod = stModule(1), lastMod = stModule(2);
const auto first = firstMod.reduced(12, 0), mid = midMod.reduced(12, 0), last = lastMod.reduced(12, 0);
auto row = [](SBox col, float y, float h) { return SBox(col.getX(), y, col.getWidth(), h); };
rect({192, 0, 1008, 44}, 0xff242628);
rect({192, 44, 1008, 210}, finish.panel);
if (!isSyn(layer) && layer >= 2) {
    const int model = editRead(layerBits[layer] + 9, 3);
    if (model == 0 || model == 5) {
        // Fine horizontal walnut grain, with a dark insert for the drawbars.
        for (int y = 45; y < 254; y += 2)
            rect({192, float(y), 1008, 1}, y % 7 < 3 ? 0x0ef0ad70 : 0x13000000);
        rect({206, 87, 481, 160}, 0xff201a17, 3);
        rect({208, 87, 477, 1}, 0xff120e0c);
    } else if (model == 1 || model == 2)
        rect({192, 44, 1008, 5}, 0xffbf4028);
}
if (layer < 2 || isSyn(layer))
    for (float x : {529.f, 861.f})
        rect({x, 58, 1, 180}, isSyn(layer) ? 0xff374041 : finish.rule);
const int base = layerBits[layer];
int sustain = base + (isSyn(layer) ? 63 : layer < 2 ? 9 : 8);
int stick = isSyn(layer) ? base + 58 : layer < 2 ? base + 8 : 468;
rect({205, 14, 3, 16}, accent);
text({216, 0, 98, 44}, String(partName[layer]).toUpperCase(), 17, stText, left, true);
for (float x : {528.f, 714.f, 862.f})
    rect({x, 11, 1, 22}, stLine);
button({312, 8, 72, 28}, "Presets", SK::action, parts);
button({388, 8, 48, 28}, sectionEdit ? "All" : "Edit", SK::page, stLayerEdit,
       sectionEdit || studioPage() == stLayerEdit, accent);
if (sectionEdit)
    rect({215, 35, 73, 2}, accent);
button({440, 8, 84, 28}, "Zones", SK::action, zonesButton, editRead(40, 1), accent);
button({536, 8, 88, 28}, "Sustain", SK::action, toggleSustain, editRead(sustain, 1), accent);
button({632, 8, 76, 28}, "Pitch", SK::action, toggleStick, editRead(stick, 1), accent);
int oct = synSigned(editRead(base + (isSyn(layer) ? 54 : 4), 4), 4);
button({720, 8, 28, 28}, "-", SK::action, lowerOct);
bool octaveHot =
    hit({748, 8, 80, 28}, SK::octave, 0) || studioHot(SK::action, lowerOct) || studioHot(SK::action, upperOct);
text({748, 8, 80, 28}, octaveHot ? synNumber(oct) : String("Octave"), 15, octaveHot ? accent : stText);
button({828, 8, 28, 28}, "+", SK::action, upperOct);
if (isSyn(layer)) {
    const int mode = synP(80) ? 2 : synP(0) ? 0 : 1;
    for (int i = 0; i < 3; ++i)
        button(stCell(row(lastMod, 8, 28), i, 3, 4), choiceOf(i, {"Oscillator", "Sample", "Extern"}),
               SK::action, oscMode + i, i == mode, accent);
}
plate = !isSyn(layer);
if (layer < 2) {
    auto meta = pianoMeta(layer);
    plate = false;
    button({870, 8, 112, 28}, "Piano info", SK::page, stLayerEdit, studioPage() == stLayerEdit, accent);
    if (meta.kind == 4) {
        button({990, 8, 28, 28}, "-", SK::less, stPickup);
        text({1018, 8, 142, 28}, "Pickup   " + choiceOf(editRead(base + 18, 2),
             {"Neck", "Bridge", "In phase", "Out of phase"}), 14);
        button({1160, 8, 28, 28}, "+", SK::more, stPickup);
    }
    plate = true;
    auto art = row(first, 56, 136);
    bool hot = hit(art, SK::action, source);
    if (canvas && canvas->clipRegionIntersects(art.toNearestInt()))
        studioInstrument(*canvas, art, meta.type);
    const auto inset = art.reduced(14, 0);
    text(row(inset, 64, 20), meta.type < 0 ? String("PIANO") :
         choiceOf(meta.type, {"GRAND PIANO", "UPRIGHT", "ELECTRIC", "CLAVINET", "DIGITAL", "PIANO"}),
         13, 0xfff3b688, left, true);
    auto name = soundName(layer);
    if (canvas) {
        canvas->setColour(Colour(stText));
        canvas->setFont(FontOptions("Bahnschrift", 22, Font::plain));
        canvas->drawFittedText(name == "-" ? "Select a piano" : name, 230, 82, 178, 50,
                               Justification::topLeft, 2, .85f);
    }
    text(row(inset, 155, 28).withWidth(80), "Browse", 15, hot ? stGold : stText, left);
    caret(inset.getX() + 64, 169, hot ? stGold : stSub);
    for (int i = 0; i < 3; ++i) {
        bool available = i == 0   ? meta.type >= 0 && meta.type != 3
                         : i == 1 ? meta.resonance
                                  : meta.type >= 0 && meta.type <= 2;
        auto b = stCell(row(first, 200, 36), i, 3, 4);
        String title = choiceOf(i, {"Soft release", "String res.", "Pedal noise"});
        if (available)
            button(b, title, SK::action, softRelease + i, editRead(base + 52 + i, 1), accent);
        else
            text(b, title, 14, 0xff767771);
    }
    heading(row(mid, 44, 36), "CHARACTER", stText);
    int timbre = editRead(base + 62, 3);
    choice(row(mid, 80, 36), "Timbre",
           meta.kind == 4 ? choiceOf(timbre, {"Normal", "Soft", "Treble", "Soft + Treble", "Brilliant",
                                              "Soft + Brilliant", "Treble + Brilliant", "All"})
                          : choiceOf(timbre, {"Normal", "Soft", "Mid", "Bright", "Dyno 1", "Dyno 2"}),
           128);
    choice(row(mid, 120, 36), "Keyboard touch", choiceOf(editRead(base + 55, 2), {"Heavy", "Medium", "Light"}),
           124);
    choice(row(mid, 160, 36), "Unison", choiceOf(editRead(base + 57, 2), {"Off", "I", "II", "III"}), 123);
    if (meta.v6 && meta.kind != 7)
        choice(row(mid, 200, 36), "Dyn comp", choiceOf(editRead(base + 59, 2), {"Off", "I", "II", "III"}), 125);
    else
        text(row(mid, 200, 36), "Dyn comp unavailable", 14, finish.secondary, left);
    heading(row(last, 44, 36), "GLOBAL MACROS", stText);
    for (int i = 0; i < 5; ++i) {
        auto cell = stCell(row(last, i < 3 ? 78 : 160, 80), i % 3, 3, 4);
        dial(cell, 241 + i, choiceOf(i, {"Touch", "Release", "Timbre", "Space", "Key up"}), 52);
    }
    dial(stCell(row(last, 160, 80), 2, 3, 4), 97, "Master", 52);
} else if (!isSyn(layer)) {
    plate = false;
    button({870, 8, 106, 28}, flashTop.startsWith("Organ ") && flashMid == "Synced" ? "Synced" : "Sync bars",
           SK::action, stSyncBars);
    if (!editRead(base + 9, 3))
        button({978, 8, 98, 28}, "Poly perc.", SK::action, stPolyPerc, polyPercussion(orgLayer), accent);
    int angle = editRead(508, 3);
    button({1076, 8, 112, 28}, "Stop " + (angle ? String("angle ") + String(angle) : String("angle free")),
           SK::more, stAngle);
    plate = true;

    // The drawbar bank spans half the rack. The two sections on the right each use a quarter.
    auto bank = stCell({rackX, 44, rackW, 204}, 0, 2, 12);
    auto scanner = stCell({rackX, 44, rackW, 204}, 2, 4, 12),
         rotary = stCell({rackX, 44, rackW, 204}, 3, 4, 12);
    for (auto b : {scanner, rotary})
        rect({b.getX() - 6, 58, 1, 180}, finish.rule);
    bank = bank.reduced(12, 0);
    scanner = scanner.reduced(12, 0);
    rotary = rotary.reduced(12, 0);
    button(stCell(row(bank, 56, 28), 0, 3), "Registrations", SK::action, source);
    button(stCell(row(bank, 56, 28), 1, 3), drawbarPreset() ? "Preset" : "Live", SK::action, organMemoryButton,
           drawbarPreset(), accent);
    button(stCell(row(bank, 56, 28), 2, 3), studioModel(110, editRead(base + 9, 3)), SK::cycle, 110, true,
           accent);
    static constexpr const char *stops[] = {"16'", "5 1/3'", "8'",     "4'", "2 2/3'",
                                            "2'",  "1 3/5'", "1 1/3'", "1'"};
    for (int i = 0; i < 9; ++i) {
        auto cell = stCell(row(bank, 88, 148), i, 9, 0);
        float x = cell.getCentreX();
        int n = roundToInt(menuValue(88 + i) * 8.f / 127);
        bool hot = hit(cell, SK::bar, 88 + i);
        text(cell.withHeight(20), studioCaption(SK::bar, 88 + i, stops[i]), 14, hot ? finish.accent : finish.print);
        rect({x - 6, 110, 12, 126}, 0xff100f0e, 3);
        if (n)
            rect({x - 4, 110, 8, 7 + 14.f * n}, finish.dark ? 0xffa58b6a : 0xff676461, 1);
        for (int k = 0; k <= 8; ++k)
            rect({x + 9, 117.f + 14 * k, k % 4 ? 4.f : 7.f, 1}, stDim);
        float y = 117 + 14.f * n;
        uint32 cap = i < 2 ? 0xffb17656 : i == 4 || i == 6 || i == 7 ? 0xff545660 : 0xfffffcf1;
        if (canvas && editEndpoint(88 + i))
            studioHalo(*canvas, {x - 16, y - 10, 32, 20});
        rect({x - 16, y - 8, 32, 21}, 0xff101115, 3);
        rect({x - 16, y - 10, 32, 20}, editEndpoint(88 + i) ? stBlue : hot ? stLamp : cap, 3);
        rect({x - 14, y - 9, 28, 1}, 0x70ffffff);
        rect({x - 12, y - 1, 24, 2}, 0x77333333);
    }
    heading(row(scanner, 44, 36), "SCANNER", stText);
    int model = editRead(base + 9, 3);
    button(stCell(row(scanner, 80, 36), 0, 2), model == 3 || model == 4 ? "Detune" : "Vib / Chorus", SK::toggle,
           112, editRead(base + 224, 1), accent);
    if (model != 3 && model != 4)
        button(stCell(row(scanner, 80, 36), 1, 2),
               choiceOf(scannerType(model, editRead(522, 7)), {"V1", "C1", "V2", "C2", "V3", "C3"}), SK::cycle,
               111);
    if (!model) {
        heading(row(scanner, 120, 36), "PERCUSSION", stText);
        for (int i = 0; i < 4; ++i) {
            bool on = editRead(base + 225 + i, 1);
            button(stCell(row(scanner, 160.f + (i / 2) * 40, 36), i % 2, 2),
                   on ? choiceOf(i, {"On", "Third", "Fast", "Soft"})
                      : choiceOf(i, {"Off", "Second", "Slow", "Normal"}),
                   SK::toggle, 116 - i, on, accent);
        }
    }
    heading(row(rotary, 44, 36), "ROTARY SPEAKER", stText);
    power(row(rotary, 44, 36).removeFromRight(32), 99, accent);
    dial(stCell(row(rotary, 108, 104), 0, 2), 98, "Drive", 68);
    button(stCell(row(rotary, 80, 48), 1, 2), menuValue(101) ? "Fast" : "Slow", SK::toggle, 101, menuValue(101),
           editEndpoint(101) ? stBlue : accent);
    button(stCell(row(rotary, 134, 48), 1, 2), "Stop mode", SK::toggle, 100, editRead(514, 1), accent);
    button(stCell(row(rotary, 188, 48), 1, 2), "Close mic", SK::action, closeMic, edit.organOptions & 4,
           accent);
} else {
#include "stage_studio_synth.h"
}
if (studioPage() == stEffects) {
#include "stage_studio_fx.h"
} else {
#include "stage_studio_edit.h"
}
