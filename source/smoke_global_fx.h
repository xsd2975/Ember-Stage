// Enable effects from Synth A, audition only Piano A, then unlink from Piano.
{
    MemoryBlock original;
    p.getStateInformation(original);
    selectView(Face::studioButton);
    click(22, 288);
    if (!waitEdit() || ui.focused != 2 || !(p.layers[0] & 4))
        return 707;
    p.solo = 0;
    strike(0, 60); // settle the gain after changing solo
    auto dry = strike(0, 60);
    auto difference = [&] {
        auto audio = strike(0, 60);
        for (int ch = 0; ch < 2; ++ch)
            audio.addFrom(ch, 0, dry, ch, 0, 4096, -1.f);
        return audio.getMagnitude(0, 4096);
    };
    float noise = difference();
    std::cout << "Piano A peak " << dry.getMagnitude(0, 4096) << ", repeat delta " << noise << std::endl;
    if (dry.getMagnitude(0, 4096) < .001f || noise > 1.e-5f)
        return 708;
    for (int i : {5, 3, 4}) {
        click(76, 288);
        click(300.f + 162.5f * i, 270);
        const int bit = ui.fxSwitches[i];
        if (ui.focused != 2 || ui.studioFx != i || ui.fxGlobal(bit) || ui.fxRead(bit))
            return 709;
        click(233.f + 162.5f * i, 275);
        if (!waitEdit() || !ui.fxRead(bit))
            return 710;
        ui.fxWrite(i == 3 ? 293 : bit + 1, 7, 127);
        ui.commitPatch();
        if (!waitEdit())
            return 711;
        p.solo = 0;
        click(275, 393);
        if (!waitEdit() || !ui.fxGlobal(bit))
            return 712;
        float wet = difference();
        click(76, 172);
        click(275, 393);
        if (!waitEdit() || ui.focused != 0 || ui.fxGlobal(bit))
            return 713;
        float off = difference();
        std::cout << ui.fxNames[i] << " Piano A vs dry: global " << wet << ", off " << off << std::endl;
        if (wet <= .0001f || off >= 1.e-5f || ui.fxRead(bit) || !ui.editRead(660 * 8 + bit, 1))
            return 714;
        click(752, 472);
        if (!waitEdit() || !ui.fxGlobal(bit) || !ui.fxRead(bit))
            return 719;
        click(824, 472);
        if (!waitEdit() || ui.fxGlobal(bit) || ui.fxRead(bit))
            return 720;
    }
    p.solo = -1;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())
        return 715;
    ui.timerCallback();
    std::cout << "PASS: Global FX restores independent layers and dry stereo audio" << std::endl;
}
