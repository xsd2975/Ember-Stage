// Actual processor output, with MIDI input at a nonzero sample offset.
// One step is 1200 samples at 48 kHz and free rate 127. Tied into
// step two, a rest, then the second input key on step four.
{
    Piano rig;
    rig.prepareToPlay(48000, 4096);
    auto ready = [&]() {
        for (int i = 0; i < 3000 && rig.busy(); ++i)
            Thread::sleep(10);
        return rig.programReady() && !rig.busy() && !rig.currentPreset().containsIgnoreCase("failed");
    };
    EditState e;
    int rev, gen;
    if (!ready() || !rig.readEdit(e, rev, gen))
        return 311;
    constexpr int perf = 363 * 8;
    e.io.force |= 4;
    e.ext.echo = true;
    e.set(perf + 80, 1, 1);
    e.set(perf + 54, 4, 0);
    e.set(perf + 126, 1, 0);
    e.set(perf + 127, 1, 1);
    e.set(perf + 128, 2, 0);
    e.set(perf + 130, 1, 1);
    e.set(perf + 131, 1, 1);
    e.set(perf + 132, 7, 0);
    e.set(perf + 163, 3, 0);
    e.set(perf + 166, 1, 0);
    e.set(perf + 167, 7, 127);
    e.set(perf + 198, 4, 2);
    e.set(perf + 202, 24, 0);
    e.set(perf + 226, 8, 0);
    e.set(perf + 234, 24, 0);
    e.set(perf + 258, 8, 0x32);
    e.set(perf + 266, 24, 0);
    e.set(perf + 290, 8, 0);
    rig.layers[0] = 4;
    rig.globalChannel = 1;
    rig.externChannels[0] = 12;
    rig.ctrlMode = 2;
    rig.transposeOut = true;
    if (!rig.sendEdit(e, gen) || !ready())
        return 312;
    AudioBuffer<float> audio(2, 4096);
    MidiBuffer midi;
    auto events = [&]() {
        const ScopedLock lock(rig.getCallbackLock());
        rig.processBlock(audio, midi);
        std::vector<int> actual;
        for (auto item : midi) {
            auto msg = item.getMessage();
            if (msg.isNoteOnOrOff()) {
                actual.push_back(item.samplePosition);
                actual.push_back(msg.getChannel());
                actual.push_back(msg.getNoteNumber());
                actual.push_back(msg.isNoteOn() ? msg.getVelocity() : 0);
            }
        }
        midi.clear();
        if (audio.getMagnitude(0, 4096) > .000001f)
            throw 313;
        return actual;
    };
    for (int key : {60, 64})
        midi.addEvent(MidiMessage::noteOn(1, key, (uint8)97), 27);
    if (events() != std::vector<int>{27,12,60,97, 2027,12,60,0, 3627,12,64,97})
        return 314;
    rig.externChannels[0] = 13;
    if (events() != std::vector<int>{0,12,64,0})
        return 315;
    e.set(perf + 128, 2, 2); // Gate must have no effect in Extern mode.
    if (!rig.sendEdit(e, gen) || !ready())
        return 316;
    midi.addEvent(MidiMessage::noteOn(1, 60, (uint8)97), 59);
    midi.addEvent(MidiMessage::noteOff(1, 60), 3894);
    if (events() != std::vector<int>{59,13,60,97, 3894,13,60,0})
        return 317;
    std::cout << "PASS: Extern Arp, pattern ties, rest, sample offsets, channel release and Gate bypass"
              << std::endl;
}
