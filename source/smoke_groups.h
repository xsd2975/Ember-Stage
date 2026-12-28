// Exercise the actual UI with a detached copy of the current edit. None of
// the test changes is submitted to the audio thread. Restore the old Program
// at the end to clear transient focus, redo, wheel and page state.
{
    MemoryBlock originalGroup;
    p.getStateInformation(originalGroup);
    using Map = Piano::MidiMap;
    ui.syncEditor();
    ui.exitProgramUI();
    ui.focusLayer(5);
    ui.edit.set(2852, 3, 0);
    ui.edit.set(2855, 1, 1);
    const int b = 564 * 8, perf = 414 * 8;
    ui.edit.set(b + 132, 8, 177);   // LFO rate wheel
    ui.edit.set(b + 220, 8, 100);   // Filter frequency wheel
    ui.edit.set(perf + 234, 8, 37); // last four gate cells
    for (auto &g : Map::synthGroups) {
        ui.shifted = true;
        ui.recorded = false;
        ui.hardwareAction(g.button);
        ui.shifted = false;
        if (!ui.editRead(g.flag, 1))
            return 401;
        for (int i : {0, 2})
            for (int j = 0; j < g.width(); ++j)
                if (ui.editRead(g.start(i) + j, 1) != ui.editRead(g.start(1) + j, 1))
                    return 402;
    }
    if (!ui.editRead(2855, 1))
        return 403;
    // UI: arp pattern, Morph, master clock, Filter bypass. Test both sides
    // of each boundary as well, with the actual focus on B.
    ui.synWrite(perf + 296, 2, 2);
    ui.synWrite(b + 179, 8, 193);
    ui.synWrite(b + 332, 1, 1);
    ui.synWrite(perf + 166, 1, 1);
    ui.synWrite(perf + 298, 2, 3);
    ui.synWrite(b + 187, 7, 99);
    ui.synWrite(b + 333, 7, 99);
    Piano::MidiFocus f{};
    f.synth = 2;
    Piano::applyMidiEdit(ui.edit, f, 3, 80, 4);
    Piano::applyMidiEdit(ui.edit, f, 3, 72, 1);
    Piano::applyMidiEdit(ui.edit, f, 0, 59, 17);
    for (int i = 0; i < 3; ++i) {
        int v = (516 + 48 * i) * 8, a = (363 + 51 * i) * 8;
        if (ui.editRead(a + 296, 2) != 2 || ui.editRead(v + 179, 8) != 193 || !ui.editRead(v + 332, 1) ||
            !ui.editRead(a + 166, 1) || ui.editRead(v + 121, 3) != 4 || ui.editRead(a + 128, 2) != 1 ||
            ui.editRead(v + 213, 7) != 17)
            return 404;
        if (i != 1 &&
            (ui.editRead(a + 298, 2) == 3 || ui.editRead(v + 187, 7) == 99 || ui.editRead(v + 333, 7) == 99))
            return 405;
    }
    EditState recalled = ui.edit;
    recalled.set(b + 213, 7, 27);
    Piano::applySynthPresetGroups(recalled, 5, 32);
    if (Map::read(recalled, 2852, 4) != 7 || Map::read(recalled, 516 * 8 + 213, 7) != 17)
        return 406;
    recalled.set(2852, 1, 1);
    Piano::applySynthPresetGroups(recalled, -1, 32);
    if (Map::read(recalled, 2852, 4) != 15 || Map::read(recalled, 516 * 8 + 213, 7) != 27)
        return 407;
    // A new source cannot rewrite its grouped siblings. Sound Init retains
    // the selected wave, Layer Init resets it.
    ui.edit.set(b + 11, 6, 2);
    ui.recorded = false;
    ui.synInit();
    if (ui.synV(11, 6) != 2 || ui.editRead(2852, 3) || ui.editRead(516 * 8 + 213, 7) != 17)
        return 408;
    ui.undoPatch();
    if (ui.editRead(2852, 3) != 7 || ui.synV(213, 7) != 17)
        return 409;
    // Keep B as the last focused synth layer while switching to Organ.
    ui.focusLayer(3);
    ui.edit.set(715 * 8 + 33, 7, 88);
    ui.shifted = true;
    ui.hardwareAction(200);
    if (ui.fxSynthGroup)
        return 410;
    ui.recorded = false;
    ui.hardwareAction(202);
    ui.shifted = false;
    if (!ui.fxSynthGroup || ui.focused != 5 || ui.editRead(660 * 8 + 33, 7) != 88 ||
        ui.editRead(770 * 8 + 33, 7) != 88)
        return 411;
    ui.recorded = false;
    ui.initFocusedLayer();
    if (ui.fxSynthGroup || ui.editRead(2852, 3) || !ui.synP(0) || ui.synV(11, 6) ||
        ui.editRead(516 * 8 + 213, 7) != 17)
        return 412;
    ui.undoPatch();
    if (!ui.fxSynthGroup || ui.editRead(2852, 3) != 7 || ui.synV(11, 6) != 2)
        return 413;
    ui.pending = false;
    p.setStateInformation(originalGroup.getData(), (int)originalGroup.getSize());
    if (!waitEdit())
        return 414;
    std::cout << "PASS: panel and MIDI Synth groups, Morph boundaries, layer recall, FX focus and undo"
              << std::endl;
}
