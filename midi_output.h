// Only locally generated events reach Global Out. Parameter writes are
// coalesced by address between blocks, including complete NRPN packets.
MidiBuffer localEvents, outgoing;
std::atomic<int> pendingAddress{-1}, pendingPartAddress{-1};
std::atomic<int> pendingControls[4][128]{};
std::atomic<bool> controlsDirty{false};
struct LocalKey { int channel = 0, pitch = 0; };
LocalKey sentNotes[128]{};
bool panicOutput = false;
int sentGeneration = -1, previousFocus = 0;
int previousMorph[3]{}, previousVolume = -1;
ProgramPanel previousPanel{};
int globalOut() const {
    const int ch = globalChannel.load();
    return ch == 17 ? 1 : ch;
}
void localProgram(int address) {
    if (pcMode.load() & 1)
        pendingAddress = address;
}
void publishEdit(const EditState &before, const EditState &after) {
    if (!(ctrlMode.load() & 1) || !globalChannel.load())
        return;
    sendMidiEdits(before, after, decodeFocus(midiFocus.load()), [&](int group, int k, int v) {
        if (group && !useNrpn)
            return;
        pendingControls[group][k] = v + 1;
        controlsDirty = true;
    });
}
void outgoingNote(int at, int key, int vel) {
    auto &old = sentNotes[key];
    if (old.channel) {
        outgoing.addEvent(MidiMessage::noteOff(old.channel, old.pitch), at);
        old = {};
    }
    const int ch = globalOut();
    if (!vel || !ch)
        return;
    int pitch = key;
    if (transposeOut)
        pitch += totalTranspose();
    if (isPositiveAndBelow(pitch, 128)) {
        outgoing.addEvent(MidiMessage::noteOn(ch, pitch, (uint8)vel), at);
        old = {ch, pitch};
    }
}
void stopOutputs(int at) {
    for (int i = 0; i < 128; ++i)
        outgoingNote(at, i, 0);
    externPanic(outgoing, at);
    panicOutput = false;
}
void snapshotMidiPanel() {
    previousPanel = capture(panel);
    previousFocus = midiFocus;
    previousVolume = roundToInt(knobs[0]->get() * 127.f);
    for (int i = 0; i < 3; ++i)
        previousMorph[i] = morph[i].load();
}
void sendPanelChanges() {
    const int ch = globalOut();
    auto cc = [&](int k, int v) { outgoing.addEvent(MidiMessage::controllerEvent(ch, k, v), 0); };
    if (panicOutput)
        stopOutputs(0);
    if (int pos = pendingAddress.exchange(-1); pos >= 0 && ch && (pcMode.load() & 1)) {
        cc(0, int(pos >= bankCapacity));
        cc(32, pos >= bankCapacity ? 0 : pos / 128);
        outgoing.addEvent(MidiMessage::programChange(ch, pos % 128), 0);
    }
    if (int address = pendingPartAddress.exchange(-1); address >= 0 && ch && (pcExtMode.load() & 1)) {
        cc(0, address / 512);
        cc(32, address / 128 % 4);
        outgoing.addEvent(MidiMessage::programChange(ch, address % 128), 0);
    }
    const bool send = ch && (ctrlMode.load() & 1);
    if (sentGeneration != generation) {
        sentGeneration = generation;
        snapshotMidiPanel();
    }
    if (send) {
        const auto current = capture(panel);
        const auto &prev = previousPanel;
        const int vol = roundToInt(knobs[0]->get() * 127.f);
        if (previousVolume != vol)
            cc(7, vol);
        if (prev.scene != current.scene)
            cc(8, current.scene ? 127 : 0);
        auto f = decodeFocus(midiFocus.load()), old = decodeFocus(previousFocus);
        if (old.sectionEdit != f.sectionEdit)
            cc(118, f.sectionEdit ? 127 : 0);
        if (midiSection(old.fx) != midiSection(f.fx))
            cc(31, midiSection(f.fx));
        for (int s = 0; s < 2; ++s)
            for (int sec = 0; sec < 3; ++sec) {
                int mask = sectionBits(sec, current.masks[s]);
                int oldMask = sectionBits(sec, prev.masks[s]);
                if (bool(oldMask) != bool(mask))
                    cc(sectionCC[s][sec], mask ? 127 : 0);
                if (mask && mask != oldMask)
                    cc(maskCC[s][sec], mask);
                int a = sec == 0 ? f.organ : sec == 1 ? f.piano : f.synth;
                int b = sec == 0 ? old.organ : sec == 1 ? old.piano : old.synth;
                if (s == current.scene && a != b)
                    cc(focusCC[s][sec], a);
            }
        for (int i = 0; i < 7; ++i)
            if (prev.levels[i] != current.levels[i])
                cc(levelCC[i], current.levels[i]);
        for (int i = 0; i < 9; ++i)
            if (prev.bars[i] != current.bars[i])
                cc(16 + i, (current.bars[i] * 127 + 4) / 8);
        if (current.drive != prev.drive)
            cc(110, current.drive);
        if (current.rotary != prev.rotary)
            cc(108, current.rotary == 2 ? 127 : 0);
    }
    if (controlsDirty.exchange(false))
        for (int group : {0, 2, 3})
            for (int k = 0; k < 128; ++k) {
                int value = pendingControls[group][k].exchange(0) - 1;
                if (!send || value < 0 || (group && !useNrpn))
                    continue;
                if (group) {
                    cc(99, group);
                    cc(98, k);
                    cc(6, 0);
                }
                cc(group ? 38 : k, value);
            }
}
void sendDevice(uint8 status, uint8 k, uint8 v) {
    const int ch = globalOut();
    if (ch && (deviceMode.load() & 1)) {
        const uint8 raw[] = {(uint8)(status | (ch - 1)), k, v};
        outgoing.addEvent(raw, status == 208 ? 2 : 3, 0);
    }
    if (localOn)
        externEvent(outgoing, 0, status, k, v, true);
}
