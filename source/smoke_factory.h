// Build a Stage 4 CBIN from local init values. No vendor presets are embedded.
{
    MemoryBlock original;
    p.getStateInformation(original);
    uint8 init[824]{};
    em_init_base(init);
    auto make = [&](const char *tag, int start, int length, uint8 flags) {
        std::vector<uint8> data(44 + length);
        memcpy(data.data(), "CBIN", 4);
        data[4] = 1;
        memcpy(data.data() + 8, tag, 4);
        data[20] = 201;
        memcpy(data.data() + 44, init + start, length);
        data[49] = (data[49] & 3) | flags;
        uint32 crc = 0xffffffffu;
        for (size_t i = 44; i < data.size(); ++i) {
            crc ^= data[i];
            for (int j = 0; j < 8; ++j)
                crc = (crc >> 1) ^ ((crc & 1) ? 0xedb88320u : 0u);
        }
        crc = ~crc;
        memcpy(data.data() + 24, &crc, 4);
        return data;
    };
    TemporaryFile organFile(String(".ns4o"));
    auto org = make("ns4o", 45, 139, 0x20);
    if (!organFile.getFile().replaceWithData(org.data(), org.size()))
        return 431;
    auto &lib = ui.libraryView;
    ui.loadSectionFile(organFile.getFile());
    if (!lib.isVisible() || lib.choice < 0 || lib.slots.back().mask != 8 || !lib.auditioning ||
        lib.items[lib.hits[lib.choice]].file != organFile.getFile())
        return 432;
    lib.apply();
    if (!waitEdit() || !(p.layers[p.scene.load()] & 8))
        return 433;
    org.back() ^= 1;
    if (!organFile.getFile().replaceWithData(org.data(), org.size()))
        return 434;
    Face::LayerPatch patch;
    if (ui.readSectionFile(organFile.getFile(), patch).isEmpty() || patch.mask)
        return 435;
    TemporaryFile pianoPreset(String(".ns4n"));
    auto missing = make("ns4n", 180, 151, 0x08);
    if (!pianoPreset.getFile().replaceWithData(missing.data(), missing.size()))
        return 436;
    if (!ui.readSectionFile(pianoPreset.getFile(), patch).startsWith("Missing piano") || p.busy())
        return 437;
    if (p.hasInit() && p.artistFolder().getParentDirectory().getChildFile("index.csv").existsAsFile() &&
        ui.sectionSource(em_library_id("White_Grand_Med_6.3"), true) != p.whiteBank())
        return 438;
    p.setStateInformation(original.getData(), (int)original.getSize());
    if (!waitEdit())
        return 439;
    std::cout << "PASS: Stage 4 section file import, preview, CRC, unresolved sources and recall"
              << std::endl;
}
