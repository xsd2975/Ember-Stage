// A separate processor with no editor, no physical MIDI ports. The preceding
// bank tests put a known user Program in H:88 using a temporary file.
{
    Piano rig;
    rig.prepareToPlay(48000, 256);
    auto loaded = [&]() {
        for (int count = 0; count < 3000 && rig.busy(); ++count)
            Thread::sleep(10);
        return !rig.busy() && rig.programReady() && !rig.currentPreset().containsIgnoreCase("failed");
    };
    if (!loaded() || !rig.producesMidi())
        return 164;
    AudioBuffer<float> b(2, 256);
    MidiBuffer m;
    auto process = [&] {
        const ScopedLock audio(rig.getCallbackLock());
        rig.processBlock(b, m);
        return b.getMagnitude(0, 256);
    };
    auto cc = [&](int k, int v, int ch = 1, int at = 0) {
        m.addEvent(MidiMessage::controllerEvent(ch, k, v), at);
    };
    auto has = [&](int type, int ch, int k, int v = -1, int at = -1) {
        for (auto e : m)
            if (e.numBytes >= 2 && e.data[0] == (type | (ch - 1)) && e.data[1] == k &&
                (v < 0 || (e.numBytes > 2 && e.data[2] == v)) && (at < 0 || at == e.samplePosition))
                return true;
        return false;
    };
    auto note = [&](int ch, bool down, int at = 0) {
        m.addEvent(down ? MidiMessage::noteOn(ch, 60, (uint8)110) : MidiMessage::noteOff(ch, 60), at);
    };
    auto hit = [&](int ch) {
        rig.reset();
        m.clear();
        note(ch, true, 25);
        float peak = 0;
        for (int i = 0; i < 12; ++i) {
            peak = jmax(peak, process());
            m.clear();
        }
        return peak;
    };
    if (hit(4) <= .00001f)
        return 165;
    rig.globalChannel = 2;
    if (hit(4) > .000001f || hit(2) <= .00001f)
        return 166;
    rig.layerChannels[0] = 4;
    if (hit(4) <= .00001f)
        return 167;
    rig.layerChannels[0] = 0;
    EditState e;
    int rev, gen;
    if (!rig.readEdit(e, rev, gen))
        return 168;
    e.auxEnabled = true;
    e.auxMask = 1;
    e.auxCurve = 0;
    rig.auxChannel = 15;
    if (!rig.sendEdit(e, gen) || !loaded() || hit(2) > .000001f || hit(15) <= .00001f)
        return 169;
    rig.reset();
    rig.localOn = false;
    rig.keyboard.noteOn(1, 60, .8f);
    if (process() > .000001f || !has(144, 2, 60))
        return 170;
    m.clear();
    rig.globalChannel = 1;
    rig.keyboard.noteOff(1, 60, 0);
    process();
    if (!has(128, 2, 60))
        return 171;
    m.clear();
    rig.localOn = true;
    rig.globalChannel = 17;
    rig.ctrlMode = 3;
    cc(99, 3); cc(98, 51); cc(6, 0); cc(38, 2, 3);
    cc(59, 84, 1, 45);
    process();
    if (!m.isEmpty() || !loaded() || !rig.readEdit(e, rev, gen))
        return 172;
    constexpr int voice = 516 * 8;
    const int prevType = Piano::MidiMap::read(e, voice + 210, 3);
    if (Piano::MidiMap::read(e, voice + 213, 7) != 84)
        return 173;
    cc(38, (prevType + 1) % 6);
    process();
    if (!m.isEmpty() || !loaded() || !rig.readEdit(e, rev, gen) ||
        Piano::MidiMap::read(e, voice + 210, 3) != (prevType + 1) % 6)
        return 174;
    e.set(voice + 210, 3, prevType);
    e.set(voice + 213, 7, 27);
    if (!rig.sendEdit(e, gen) || !loaded())
        return 175;
    process();
    if (!has(176, 1, 59, 27) || !has(176, 1, 99, 3) || !has(176, 1, 98, 51) ||
        !has(176, 1, 6, 0) || !has(176, 1, 38, prevType))
        return 176;
    m.clear();
    cc(33, 0); cc(7, 60); cc(115, 2); cc(59, 47);
    process();
    if (!loaded() || !rig.readEdit(e, rev, gen) || rig.layers[0] != 0 ||
        Piano::MidiMap::read(e, voice + 96 * 8 + 213, 7) != 47 ||
        std::abs(rig.knobs[0]->get() - 60 / 127.f) > .0001f || !m.isEmpty())
        return 177;
    cc(33, 127);
    process();
    if (rig.layers[0] != 1)
        return 178;
    cc(42, 127);
    process();
    if (!loaded() || rig.layers[0] != 5 || rig.artistPanel().kinds[2] == 0 || !m.isEmpty() ||
        hit(1) <= .000001f)
        return 188; // Piano A is on Aux, only the newly enabled Synth A can sound.
    cc(61, 0);
    process();
    if (rig.layers[0] != 1 || !m.isEmpty())
        return 189;
    rig.localProgram(511);
    process();
    if (!has(176, 1, 0, 0) || !has(176, 1, 32, 3) || !has(192, 1, 127))
        return 190;
    std::cout << "PASS: Global / Layer / Aux, Local Off, CC, channel-safe NRPN and feedback filtering" << std::endl;
    rig.reset();
    m.clear();
    rig.ctrlMode = 2;
    cc(0, 0); cc(32, 3);
    m.addEvent(MidiMessage::programChange(1, 127), 17);
    process();
    if (!loaded() || rig.bankHint != 511 || rig.currentPreset() != "Smoke Test" || rig.level(0) != 47)
        return 179;
    m.clear();
    cc(0, 1); cc(32, 0);
    m.addEvent(MidiMessage::programChange(1, 3), 1);
    process();
    if (!loaded() || rig.liveSlot != 3 || !m.isEmpty())
        return 180;
    if (!rig.readEdit(e, rev, gen))
        return 181;
    constexpr int perf = 363 * 8;
    e.io.force |= 4;
    e.set(perf + 80, 1, 1);
    e.set(perf + 111, 7, 27);
    e.set(perf + 300, 7, 95);
    e.set(perf + 54, 4, 0);
    e.set(62, 1, 0);
    e.ext.echo = true;
    auto &ext = e.ext.layers[0];
    ext.msb = 4; ext.lsb = 5;
    ext.cc[0] = 76; ext.cc[1] = 77;
    ext.sendOnLoad = true;
    rig.layers[0] = 4;
    rig.externChannels[0] = 12;
    rig.globalChannel = 1;
    rig.auxChannel = 9;
    rig.transposeOut = true;
    if (!rig.sendEdit(e, gen) || !loaded() || rig.artistPanel().kinds[2] != 255)
        return 182;
    MemoryBlock state;
    rig.getStateInformation(state);
    rig.externChannels[0] = 8;
    rig.setStateInformation(state.getData(), (int)state.getSize());
    if (!loaded() || rig.externChannels[0] != 12 || rig.auxChannel != 9 || !rig.transposeOut)
        return 183;
    m.clear();
    note(1, true, 59);
    if (process() > .000001f || !has(176, 12, 0, 4) || !has(176, 12, 32, 5) ||
        !has(192, 12, 27) || !has(176, 12, 76, 95) || !has(144, 12, 60, 110, 59))
        return 184;
    m.clear();
    rig.externChannels[0] = 13;
    process();
    if (!has(128, 12, 60) || has(144, 13, 60))
        return 185;
    m.clear();
    note(1, false);
    note(1, true, 18);
    note(1, false, 183);
    process();
    if (!has(144, 13, 60, 110, 18) || !has(128, 13, 60, 0, 183))
        return 186;
    m.clear();
    rig.globalChannel = 13;
    note(13, true);
    process();
    if (!m.isEmpty())
        return 187;
    std::cout << "PASS: headless Bank / Live PC, Extern send-on-load, release, offsets and echo guard" << std::endl;
}
