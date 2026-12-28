// Included in Smoke's main. Use only local copies, never the live loader.
{
    using Map = Piano::MidiMap;
    Piano::MidiFocus focus{1, 1, 2, 6};
    EditState base{};
    base.io.version = 313;
    // A nonzero base exercises the same XOR representation as factory banks.
    base.io.base[516 + 48 * 2 + 26] = 0x27;
    for (auto field : Map::fields) {
        EditState after = base;
        if (!Piano::isMidiEdit(field.group, field.number) ||
            !Piano::applyMidiEdit(after, focus, field.group, field.number, 127) ||
            Piano::applyMidiEdit(after, focus, field.group, field.number, 127))
            return 195;
        EditState receiver = base;
        int sent = 0;
        Piano::sendMidiEdits(base, after, focus, [&](int group, int number, int value) {
            if (group != field.group || number != field.number || !isPositiveAndBelow(value, 128) ||
                !Piano::applyMidiEdit(receiver, focus, group, number, value))
                sent = -10;
            ++sent;
        });
        if (sent != 1 || std::memcmp(after.io.delta, receiver.io.delta, sizeof(after.io.delta))) {
            std::cerr << "Controller roundtrip " << field.group << "/" << field.number << std::endl;
            return 196;
        }
    }
    if (Piano::isMidiEdit(2, 32) || Piano::isMidiEdit(3, 4) || Piano::isMidiEdit(1, 59) ||
        Piano::applyMidiEdit(base, focus, 0, 59, 128) || Piano::applyMidiEdit(base, focus, 2, 40, -1))
        return 197;
    EditState edit = base;
    auto cc = [&](int n, int v) { Piano::applyMidiEdit(edit, focus, 0, n, v); };
    auto nrpn = [&](int g, int n, int v) { Piano::applyMidiEdit(edit, focus, g, n, v); };
    constexpr int a = 516 * 8, b = 564 * 8, c = 612 * 8;
    cc(59, 49);
    nrpn(3, 51, 3);
    nrpn(3, 49, 1);
    if (Map::read(edit, a + 213, 7) || Map::read(edit, b + 213, 7) ||
        Map::read(edit, c + 213, 7) != 49 || Map::read(edit, c + 210, 3) != 3 ||
        Map::read(edit, c + 277, 2) != 1)
        return 198;
    edit.set(c + 220, 8, 102);
    edit.set(b + 333, 7, 55);
    cc(25, 127);
    cc(59, 83);
    for (int start : {a, b, c})
        if (Map::read(edit, start + 213, 7) != 83 || Map::read(edit, start + 220, 8) != 102)
            return 199;
    if (Map::read(edit, b + 333, 7) != 55)
        return 200;
    cc(25, 0);
    cc(59, 11);
    cc(40, 0);
    cc(41, 127);
    cc(55, 60);
    cc(44, 66);
    if (Map::read(edit, a + 213, 7) != 83 || Map::read(edit, c + 213, 7) != 11 ||
        Map::read(edit, 2759, 7) != 68 || Map::read(edit, 2790, 7) != 60 ||
        Map::read(edit, c + 55, 6) != 60 || Map::read(edit, 465 * 8 + 54, 4) != 1)
        return 201;
    edit.set(40, 1, 1);
    cc(44, 62);
    nrpn(2, 40, 3);
    nrpn(2, 18, 1);
    cc(24, 127);
    if (Map::read(edit, 465 * 8 + 54, 4) != 14 || Map::read(edit, 210 * 8 + 57, 2) != 3 ||
        Map::read(edit, 198 * 8 + 57, 2) || !Map::read(edit, 99 * 8 + 225) ||
        Map::read(edit, 99 * 8 + 184, 4) != 8 || Map::read(edit, 68 * 8 + 184, 4))
        return 202;
    nrpn(2, 16, 1);
    nrpn(2, 19, 2);
    nrpn(2, 16, 2);
    nrpn(2, 19, 3);
    nrpn(2, 16, 0);
    nrpn(2, 19, 5);
    if (Map::read(edit, 522, 7) != 91)
        return 203;
    constexpr int org = 130 * 8, synthC = 770 * 8;
    edit.set(org + 272, 8, 25);
    edit.set(synthC + 241, 7, 113);
    cc(94, 49);
    nrpn(2, 88, 1);
    cc(29, 127);
    cc(93, 81);
    if (!Map::read(edit, 80) || !Map::read(edit, org + 232) ||
        Map::read(edit, org + 234, 14) != (49 * 128 + 113) || Map::read(edit, org + 272, 8) != 25 ||
        Map::read(edit, 222 * 8 + 293, 7) != 81)
        return 204;
    cc(29, 0);
    cc(93, 13);
    cc(101, 81);
    if (Map::read(edit, org + 293, 7) || Map::read(edit, org + 232) || Map::read(edit, synthC + 293, 7) != 13 ||
        Map::read(edit, synthC + 188, 7) != 81)
        return 205;
    focus.sectionEdit = focus.fxSynthGroup = true;
    nrpn(3, 80, 4);
    cc(113, 28);
    if (Map::read(edit, a + 121, 3) != 4 || Map::read(edit, b + 121, 3) != 4 ||
        Map::read(edit, 660 * 8 + 364, 7) != 28 || Map::read(edit, org + 364, 7))
        return 206;
    // Nested Globals, different sources, host recall and unlinking from a
    // third layer. Preserve even the inactive values and fine tempo bits.
    focus = {};
    edit = base;
    edit.set(org + 223, 9, 481);
    edit.set(org + 232, 16, 52173);
    edit.set(org + 272, 21, 4321);
    edit.set(org + 355, 8, 77);
    edit.set(org + 363, 16, 32787);
    edit.set(org + 393, 8, 133);
    auto expected = edit;
    cc(28, 127);
    cc(117, 92);
    expected.set(222 * 8 + 224, 7, 92);
    focus.fx = 2;
    cc(29, 127);
    cc(93, 75);
    expected.set(660 * 8 + 293, 7, 75);
    focus.fx = 6;
    cc(30, 127);
    cc(113, 46);
    expected.set(synthC + 364, 7, 46);
    XmlElement state("Ember");
    edit.save(state, p.libraryPaths());
    edit = base;
    if (!edit.restore(state, p.libraryPaths()))
        return 716;
    focus.fx = 3;
    cc(29, 0);
    cc(28, 0);
    cc(30, 0);
    if (std::memcmp(edit.io.delta, expected.io.delta, sizeof(edit.io.delta)))
        return 717;
    edit.set(81, 1, 1); // imported global, no saved layer history
    focus.fx = 2;
    focus.fxSynthGroup = true;
    cc(30, 0);
    if (Map::read(edit, org + 363) || !Map::read(edit, synthC + 363) || !Map::read(edit, 660 * 8 + 363))
        return 718;
    std::cout << "PASS: " << std::size(Map::fields)
              << " MIDI edits, feedback, focus, section links, global FX and reserved bits" << std::endl;
}
