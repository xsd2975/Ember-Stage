// Global tuning must survive host recall, but never alter a Program snapshot.
{
    MemoryBlock original, tuned;
    p.getStateInformation(original);
    auto patch = p.captureProgram().data;
    ui.shifted = true;
    ui.hardwareAction(146);
    ui.shifted = false;
    ui.hardwareAction(143);
    ui.hardwareAction(141, 7);
    ui.hardwareAction(143);
    ui.hardwareAction(141, -51);
    ui.hardwareAction(143);
    ui.hardwareAction(141, -1);
    if (p.globalTranspose != 6 || p.fineTune != -50 || !p.dimLeds || patch != p.captureProgram().data)
        return 211;
    p.sound[Piano::tonewheelMode] = 2;
    p.sound[Piano::clickLevel] = 1;
    p.getStateInformation(tuned);
    ui.hardwareAction(143);
    ui.hardwareAction(149);
    ui.hardwareAction(149);
    if (p.globalTranspose != 6 || ui.systemConfirm)
        return 212;
    ui.hardwareAction(149);
    ui.hardwareAction(148);
    ui.hardwareAction(158);
    if (p.globalTranspose || p.fineTune || p.dimLeds || patch != p.captureProgram().data ||
        p.sound[Piano::tonewheelMode] != 1 || p.sound[Piano::clickLevel] != 0)
        return 213;
    p.setStateInformation(tuned.getData(), (int)tuned.getSize());
    if (!waitEdit() || p.globalTranspose != 6 || p.fineTune != -50 || !p.dimLeds ||
        p.sound[Piano::tonewheelMode] != 2 || p.sound[Piano::clickLevel] != 1)
        return 214;
    p.transposeOut = true;
    p.globalChannel = 2;
    p.localOn = false;
    AudioBuffer<float> block(2, 128);
    MidiBuffer m;
    auto note = [&](bool down) {
        const ScopedLock audio(p.getCallbackLock());
        m.clear();
        if (down)
            p.keyboard.noteOn(1, 60, .8f);
        else
            p.keyboard.noteOff(1, 60, 0);
        p.processBlock(block, m);
        for (auto event : m)
            if (event.numBytes == 3 && event.data[0] == (down ? 0x91 : 0x81) && event.data[1] == 66)
                return true;
        return false;
    };
    if (!note(true))
        return 215;
    p.globalTranspose = -4;
    if (!note(false))
        return 216;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit() || p.globalTranspose || p.fineTune || p.dimLeds)
        return 217;
    std::cout << "PASS: system OLED, tuning, LED level, reset, project and MIDI release" << std::endl;
}
