// The processor has no dependency on a live editor for extended bank PC.
{
    MemoryBlock original;
    p.getStateInformation(original);
    ui.setMemoryProtect(false);
    for (int sec = 0; sec < 3; ++sec) {
        ui.libraryView.openParts(sec, -1, false);
        auto slots = ui.libraryView.slots;
        auto n = Piano::partCapacity(sec);
        if (slots.size() != size_t(n + 3))
            return 421;
        slots[n - 1] = slots[n + 1];

        if (!ui.writeLayerBank(sec, slots, {}))
            return 422;
        ui.libraryView.close();
    }
    ui.setMemoryProtect(true);
    p.pcMode = 0;
    p.pcExtMode = 3;
    p.globalChannel = 1;
    p.ctrlMode = 3;
    MidiBuffer stream;
    auto block = [&] {
        AudioBuffer<float> b(2, 256);
        const ScopedLock audio(p.getCallbackLock());
        p.processBlock(b, stream);
        auto result = stream;
        stream.clear();
        return result;
    };
    auto cc = [&](int k, int v) { stream.addEvent(MidiMessage::controllerEvent(1, k, v), 0); };
    auto pc = [&](int msb, int lsb) {
        cc(0, msb);
        cc(32, lsb);
        stream.addEvent(MidiMessage::programChange(1, 127), 0);
    };
    block();
    int gen = p.generation;
    pc(2, 3);
    pc(4, 0);
    pc(3, 0);
    if (!block().isEmpty() || !waitEdit() || !block().isEmpty() || gen != p.generation ||
        Piano::MidiMap::read(ui.edit, 198 * 8 + 55, 2) != 2 ||
        Piano::MidiMap::read(ui.edit, 516 * 8 + 213, 7) != 65 || p.bars[1] != 0 || p.bars[2] != 8 ||
        p.layers[0] != 1 || p.layers[1] != 0)
        return 423;
    cc(42, 127);
    cc(9, 127);
    block();
    if (!waitEdit() || p.layers[0] != 13 || !p.artistPanel().kinds[2] || !p.artistPanel().kinds[3])
        return 424;
    p.bars[1] = 5;
    pc(4, 1);
    block();
    if (!waitEdit() || p.bars[1] != 5)
        return 425;
    p.pcExtMode = 1;
    pc(4, 0);
    block();
    if (!waitEdit() || p.bars[1] != 5)
        return 426;
    ui.libraryView.openParts(2, -1, false);
    ui.libraryView.apply();
    if (!waitEdit())
        return 427;
    auto out = block();
    std::vector<int> packet;
    for (auto event : out) {
        auto m = event.getMessage();
        if (m.isController() && (m.getControllerNumber() == 0 || m.getControllerNumber() == 32))
            packet.push_back(m.getControllerValue());
        if (m.isProgramChange())
            packet.push_back(m.getProgramChangeNumber());
    }
    if (packet != std::vector<int>{2, 3, 127})
        return 428;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit() || p.pcExtMode != 3)
        return 429;
    for (int sec = 0; sec < 3; ++sec)
        if (!Face::layerFile(sec).deleteFile())
            return 430;
    std::cout << "PASS: independent PC Ext, 128/128/512 slots, no echo, inactive sections, bank bounds"
              << std::endl;
}
