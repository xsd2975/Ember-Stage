// The lower rack shares the focused layer, undo stack and live controls with Effects.
plate = true;
rect({192, 254, 1008, 194}, finish.bus);
rect({192, 254, 1008, 2}, finish.rule);
rect({192, 256, 1008, 40}, finish.strip);
const auto page = studioPage();
for (int i = 0; i < (isSyn(layer) ? 4 : 3); ++i) {
    auto b = stCell({204, 256, 820, 40}, i, 4, 1);
    if (page == i)
        rect(b, finish.bus);
    button(b, choiceOf(i, {"Effects", "Layer", "Program", "Arp pattern"}), SK::page, i,
           page == i, finish.accent);
}
text({1064, 260, 116, 32}, "Esc    /    FX", 14, finish.secondary);
auto adjust = [&](SBox b, int id, String title) {
    rect(b, finish.strip, 2);
    button(b.removeFromLeft(32), "-", SK::less, id);
    button(b.removeFromRight(32), "+", SK::more, id);
    text(b, title, 15, finish.print);
};
auto option = [&](SBox b, String name, SK kind, int id, bool enabled = true) {
    if (!enabled)
        return text(b, name, 14, finish.secondary);
    rect(b, finish.strip, 2);
    button(b, name, kind, id);
};
if (page == stArpEdit) {
    button({212, 300, 106, 32}, "Pattern", SK::action, stPatternOn, synP(130));
    int pat = synPattern();
    adjust({322, 300, 190, 32}, stPattern, pat < 0 ? String("Custom") : String(synPatternNames[pat]));
    adjust({548, 300, 158, 32}, stLength, String(synLength()) + " steps");
    button({718, 300, 124, 32}, "Zig zag", SK::toggle, 279, synP(165));
    button({878, 300, 132, 32}, "KB hold", SK::toggle, 166, editRead(2855, 1));
    button({1024, 300, 150, 32}, "Hold exclude", SK::action, stExclude, !synP(126));
    const SBox gridBox(296, 336, 884, 108);
    for (int lane = 0; lane < 3; ++lane)
        heading({216, 359.f + 28 * lane, 78, 27}, choiceOf(lane, {"GATE", "ACCENT", "PAN"}), finish.print);
    for (int i = 0; i < 16; ++i) {
        auto col = stCell(gridBox, i, 16, 3);
        bool active = i < synLength(), playing = active && stArpStep == i && menuValue(167);
        auto number = col.withHeight(21);
        if (playing)
            rect(number, finish.accent, 2);
        text(number, String(i + 1), 14, playing ? stDark : !active ? stDim : i % 4 ? stSub : stMint);
        for (int lane = 0; lane < 3; ++lane) {
            auto b = row(col, 359.f + 28 * lane, 25);
            int v = synP(synCell(lane + 2, i), 2);
            String name = lane == 0 ? choiceOf(v, {"Short", "Full", "Tie", "Rest"}) :
                          lane == 1 ? String(v == 1 ? "On" : "-") : choiceOf(v, {"C", "L", "R", "C"});
            bool hot = active && hit(b, SK::step, lane * 16 + i);
            rect(b, !active ? 0xff1e2426 : hot ? 0xff3c5454 : playing ? 0xff244043 : finish.strip, 2);
            text(b, name, 14, !active ? 0xff5f696a : hot ? stText : v ? stMint : stSub);
        }
    }
} else {
    for (float x : {529.f, 861.f})
        rect({x, 310, 1, 124}, finish.rule);
    auto cell = [&](SBox col, int n) { return row(col, 331.f + 36 * n, 32); };
    if (page == stLayerEdit) {
        bool synth = isSyn(layer), organ = !synth && layer >= 2;
        heading(row(first, 298, 32), "SOUND SOURCE", finish.print);
        auto file = pianoFile(layer);
        bool fromFile = layer < 2 || (synth && !synP(0) && !synP(80));
        text(cell(first, 0), fromFile && file != File{} ? file.getFileName() : soundName(layer),
             17, finish.print, left, true);
        String detail = partName[layer];
        if (layer < 2 && pianoMeta(layer).version)
            detail += "    v" + String(pianoMeta(layer).version / 100., 2);
        if (fromFile && file != File{} && file == stInfoFile)
            detail += "    " + stInfoSize;
        text(cell(first, 1), detail, 15, finish.secondary, left);
        button(cell(first, 2), "Section edit   /   All " + choiceOf(layerSection(layer), {"organ", "piano", "synth"}) +
               " layers", SK::action, stSection, sectionEdit);
        heading(row(mid, 298, 32), "LAYER", finish.print);
        bool canPaste = layerClipboard.valid &&
                        layerSection(layerClipboard.source) == layerSection(layer);
        option(stCell(cell(mid, 0), 0, 2), "Copy layer", SK::action, stCopyLayer);
        option(stCell(cell(mid, 0), 1, 2), canPaste ? "Paste " + String(partName[layerClipboard.source]) : String("Paste"),
               SK::action, stPasteLayer, canPaste);
        option(stCell(cell(mid, 1), 0, 2), "Layer init", SK::action, stInitLayer);
        if (synth && !synP(80))
            option(stCell(cell(mid, 1), 1, 2), "Sound init", SK::action, stInitSound);
        if (!organ)
            option(cell(mid, 2), "Store layer preset", SK::action, stLayerStore);
        heading(row(last, 298, 32), synth ? "SYNTH" : "SECTION PRESETS", finish.print);
        if (synth) {
            int pan = synSigned(editRead(2759 + 31 * synLayer, 7), 7);
            adjust(cell(last, 0), stPan, "Pan    " + (pan ? String(pan < 0 ? "L " : "R ") +
                   String(std::abs(pan) / 6) : String("Centre")));
            adjust(cell(last, 1), stBend, "Pitch stick    " + String(bendRanges[jmin(8, synP(59, 4))]) + " st");
        }
        auto bank = cell(last, synth ? 2 : 0);
        option(stCell(bank, 0, 2), "Load section", SK::action, stSectionLoad);
        option(stCell(bank, 1, 2), "Store section", SK::action, stSectionStore);
        if (!synth)
            text(cell(last, 1), organ ? "Organ A + B" : "Piano A + B", 14, finish.secondary);
    } else if (page == stProgramEdit) {
        auto clock = p.clockInfo.load();
        int external = (clock >> 16) & 3;
        heading(row(first, 298, 32), "MASTER CLOCK", finish.print);
        if (external)
            text(cell(first, 0), String(external == 1 ? "Host    " : "MIDI    ") +
                 String((clock & 65535) / 10., 1) + " BPM", 16, finish.print);
        else
            adjust(cell(first, 0), stTempo, String(programTempo()) + " BPM");
        option(stCell(cell(first, 1), 0, 2), taps && taps < 4 ? "Tap    " + String(taps) + " / 4" : String("Tap tempo"),
               SK::action, stClockTap, !external);
        button(stCell(cell(first, 1), 1, 2), "Pedal tap", SK::action, stPedalTap, edit.pedalTap);
        option(cell(first, 2), "Keyboard sync    " + choiceOf(editRead(75, 2), {"Off", "Soft", "On", "Off"}),
               SK::action, stKbs);
        heading(row(mid, 298, 32), "PERFORMANCE", finish.print);
        button(cell(mid, 0), "Scene pedal", SK::action, stScenePedal, edit.scenePedal);
        button(cell(mid, 1), "Transpose", SK::action, stTransposeOn, editRead(62, 1));
        adjust(cell(mid, 2), stTranspose, synNumber(transposeAmount()) + " st");
        heading(row(last, 298, 32), "PROGRAM", finish.print);
        option(cell(last, 0), "Copy program", SK::action, stCopyProgram);
        option(cell(last, 1), flashTop == "REPLACE PROGRAM" ? "Confirm replace" : "Paste program",
               SK::action, stPasteProgram, copiedProgram.data.getSize() != 0);
        option(cell(last, 2), flashTop == "All FX Off" ? "All effects off" : "All FX off", SK::action, stAllFxOff);
    }
}
