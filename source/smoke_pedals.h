{
    using S = Piano::PedalSettings;
    MemoryBlock original, saved;
    p.getStateInformation(original);
    ui.shifted = true;
    ui.hardwareAction(151);
    ui.shifted = false;
    if (ui.programDial != Face::ProgramDial::pedals)
        return 331;
    auto &v = p.pedals.v;
    auto cc = [&](int key, int value, int frames = 128) {
        AudioBuffer<float> b(2, frames);
        MidiBuffer m;
        m.addEvent(MidiMessage::controllerEvent(1, key, value), 16);
        const ScopedLock lock(p.getCallbackLock());
        p.processBlock(b, m);
    };
    ui.hardwareAction(148);
    ui.hardwareAction(141, 12);
    cc(11, 50);
    if (v[S::ctrlGain] != 9 || p.morph[2] != 95)
        return 332;
    ui.hardwareAction(143);
    ui.hardwareAction(147);
    ui.hardwareAction(141, 2);
    cc(4, 94);
    if (p.morph[0] != 94 || p.sound[8] != 2)
        return 333;
    snapshot("Pedal-preview");
    ui.hardwareAction(143);
    ui.hardwareAction(147);
    ui.hardwareAction(141, 1);
    cc(64, 38);
    if (p.sustainValue != 38 || p.pedal)
        return 334;
    cc(64, 127);
    if (!p.pedal || (p.rotary ? p.rotary != 2 : !p.bypassFast))
        return 335;
    cc(64, 0);
    if (p.pedal || (p.rotary ? p.rotary != 1 : p.bypassFast.load()))
        return 336;
    ui.hardwareAction(143);
    ui.hardwareAction(141, S::sceneHold);
    cc(67, 127);
    if (!p.scene || p.softValue)
        return 337;
    ui.hardwareAction(141, 1);
    cc(67, 0);
    if (p.scene)
        return 338;
    cc(67, 127);
    cc(67, 110);
    cc(67, 0);
    if (!p.scene)
        return 339;
    cc(67, 127);
    cc(67, 0);
    ui.hardwareAction(143);
    ui.hardwareAction(141, 2);
    cc(65, 127);
    cc(65, 0);
    cc(65, 0);
    cc(65, 127);
    if (p.rotary ? p.rotary != 2 : !p.bypassFast)
        return 340;
    ui.hardwareAction(143);
    ui.hardwareAction(141, 2);
    ui.hardwareAction(148);
    ui.hardwareAction(141, S::clockTap - 1);
    for (int j = 0; j < 4; ++j) {
        cc(27, 127, 12000);
        cc(27, 0, 12000);
    }
    if (p.pedalBpm != 120)
        return 341;
    ui.hardwareAction(143);
    for (int i = 0; i < 8; ++i)
        ui.hardwareAction(143);
    ui.hardwareAction(141, 1);
    if (ui.pedalPage != 6 || v[S::footB] != S::vibrato)
        return 342;
    ui.hardwareAction(158);
    ui.shifted = true;
    ui.hardwareAction(145);
    ui.shifted = false;
    ui.commitPatch();
    if (!waitEdit() || !ui.edit.scenePedal)
        return 343;
    p.getStateInformation(saved);
    p.pedals.restore(XmlElement("Ember"));
    if (v[S::ctrlGain] || v[S::sustainType] != 1)
        return 344;
    p.setStateInformation(saved.getData(), (int)saved.getSize());
    if (!waitEdit() || v[S::footB] != S::vibrato || v[S::ctrlGain] != 9 || !ui.edit.scenePedal)
        return 345;
    cc(26, 127);
    cc(26, 0);
    if (!p.scene)
        return 346;
    cc(64, 103);
    cc(70, 120);
    cc(70, 0);
    if (!p.pedal || p.sustainValue != 103)
        return 349;
    cc(64, 0);
    v[S::footA] = v[S::footB] = S::sceneHold;
    cc(26, 127);
    cc(27, 127);
    cc(26, 0);
    if (!p.scene || p.pedal)
        return 350;
    cc(27, 0);
    if (p.scene)
        return 351;
    v[S::footA] = S::programDown;
    p.bankHint = 0;
    cc(26, 127);
    cc(26, 0);
    if (!waitEdit() || p.bankHint != 511 || p.currentPreset() != "Smoke Test")
        return 347;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit() || v[S::ctrlGain] || ui.edit.scenePedal)
        return 348;
    std::cout << "PASS: pedal OLED, gain, half damping, hold/reassign, switch polarity, tap, PC and recall"
              << std::endl;
}
