// Inside the self-painted Library. User slots are local, the last entries
// are read-only Ember starting points. No factory preset data is embedded.
int section = 0;
bool storing = false, auditioning = false;
int confirmSlot = -1;
String bankStamp, notice;
std::vector<LayerPatch> slots;
~Library() override { cancelAudition(); }
void timerCallback() override {
    repaint();
    if (face.p.previewState != Piano::Preview::loading)
        stopTimer();
}
void cancelAudition() {
    if (auditioning)
        face.p.stopPreview();
    stopTimer();
    auditioning = false;
    confirmSlot = -1;
    notice.clear();
}
void addStarts() {
    int ui = sectionParts[section][0];
    for (int j = 0; j < 3; ++j) {
        LayerPatch s;
        em_init_base(s.body.io.delta);
        s.mask = 1 << ui;
        s.category = "Ember";
        auto &b = s.body;
        int fx = fxBytes[partBus[ui]] * 8;
        if (!section) {
            constexpr const char *bars[] = {"888000000", "808000000", "888888888"};
            constexpr const char *titles[] = {"Jazz trio", "Chorale", "Full rotor"};
            s.name = titles[j];
            for (int k = 0; k < 9; ++k)
                b.set(layerBits[ui] + 32 + 19 * k, 4, bars[j][k] - '0');
            b.set(472, 1, 1);
            b.set(515, 1, j == 2);
            b.set(484, 7, j == 2 ? 55 : 18);
        } else if (section == 1) {
            if (face.p.hasInit())
                b.paths[0] = face.p.whiteBank().getFullPathName();
            else if (File(face.p.artistPath()) != face.p.tineProgram())
                continue;
            constexpr const char *titles[] = {"Natural", "Soft room", "Wide tremolo"};
            s.name = titles[j];
            b.set(layerBits[ui] + 55, 2, j == 1 ? 2 : 0);
            b.set(fx, 1, j == 2);
            b.set(fx + 64, 4, 2);
            b.set(fx + 2, 7, 49);
            b.set(fx + 33, 7, 41);
        } else {
            constexpr const char *titles[] = {"Open keys", "Dusk pad", "Pulse echo"};
            s.name = titles[j];
            int voice = 516 * 8;
            b.set(voice + 213, 7, j == 1 ? 65 : 108);
            b.set(voice + 317, 7, j == 1 ? 91 : 36);
            b.set(voice + 156, 7, j == 1 ? 16 : 1);
            b.set(voice + 187, 7, j == 1 ? 63 : 4);
            b.set(voice + 194, 7, j == 2 ? 58 : 127);
            b.set(voice + 201, 7, j == 1 ? 82 : 38);
            b.set(fx + 232, 1, j == 2);
            b.set(fx + 328, 7, 43);
        }
        b.set(fx + 363, 1, j > 0);
        b.set(fx + 364, 7, j == 1 ? 45 : 23);
        slots.push_back(std::move(s));
    }
}
void openParts(int sec, int single, bool saveMode) {
    cancelAudition();
    face.syncEditor();
    if (!face.p.programReady() || face.p.busy())
        return;
    section = sec;
    storing = saveMode;
    target = single;
    gen = face.generation;
    page = parts;
    hits.clear();
    items.clear();
    slots.clear();
    groups.clear();
    groups.add(storing ? "Destinations" : "All presets");
    group = start[0] = 0;
    dragList = hover = -1;
    search.setText({}, false);
    bool ok = readLayerBank(section, slots, bankStamp);
    if (!ok) {
        slots.clear();
        storing = false;
        notice = "Invalid bank. Original file kept.";
    } else if (storing) {
        if (!face.refreshBanks() || face.memoryProtect) {
            storing = false;
            notice = "Unlock Memory Protect in Settings to store";
        } else {
            search.setText(face.p.currentPreset() + " / User", false);
            search.selectAll();
        }
    }
    if (!storing)
        groups.set(0, "All presets");
    auto message = notice;
    if (ok && !storing)
        addStarts();
    for (int k = 0; k < (int)slots.size(); ++k) {
        auto &s = slots[k];
        if (!storing && (!s.mask || (target >= 0 && std::popcount((unsigned)s.mask) != 1)))
            continue;
        String name = s.mask ? s.name : String("Empty");
        String category = s.mask ? s.category : String("Free slots");
        String code = k < Piano::partCapacity(section) ? bankAddress(k) : "INIT";
        if (s.mask) {
            code += "  ";
            for (int j = 0; j < 3; ++j) {
                int layer = sectionParts[sec][j];
                if (layer >= 0 && (s.mask & (1 << layer)))
                    code += String::charToString('A' + j);
            }
        }
        groups.addIfNotAlreadyThere(category);
        items.push_back(
            {name, category, code, (name + " " + category + " " + code).toLowerCase(), {}, k, false});
    }
    if (!storing) populateImports({});
    filter();
    notice = message;
    if (storing) {
        for (int i = 0; i < (int)hits.size(); ++i)
            if (!slots[items[hits[i]].index].mask) {
                choice = i;
                break;
            }
        reveal();
    }
    setVisible(true);
    toFront(false);
    if (isShowing())
        search.grabKeyboardFocus();
}
void storePart(int index) {
    if (!isPositiveAndBelow(index, Piano::partCapacity(section)) || face.p.busy() || !valid())
        return;
    if (slots[index].mask && confirmSlot != index) {
        confirmSlot = index;
        notice = "Press Replace again to overwrite this slot";
        return repaint();
    }
    face.syncEditor();
    if (!valid())
        return close();
    auto patch = face.captureLayer(section, target);
    if (!patch.mask) {
        notice = "Enable the source layer or section first";
        return repaint();
    }
    auto title = search.getText().trim();
    patch.name = title.upToFirstOccurrenceOf("/", false, false).trim().substring(0, 32);
    patch.category = title.contains("/")
                         ? title.fromFirstOccurrenceOf("/", false, false).trim().substring(0, 24)
                         : String();
    if (patch.category.isEmpty())
        patch.category = "User";
    if (patch.name.isEmpty()) {
        notice = "Enter a preset name";
        return repaint();
    }
    auto old = std::move(slots[index]);
    slots[index] = std::move(patch);
    if (!face.writeLayerBank(section, slots, bankStamp)) {
        slots[index] = std::move(old);
        notice = "Protected or changed bank. Reopen Presets.";
        return repaint();
    }
    auto name = slots[index].name;
    close();
    face.flash("STORED  " + bankAddress(index), name, sectionTitle[section]);
}
void choosePart(bool preview) {
    cancelAudition();
    if (!valid() || choice < 0 || choice >= (int)hits.size() || face.p.busy())
        return;
    face.syncEditor();
    int k = items[hits[choice]].index;
    auto &entry = items[hits[choice]];
    LayerPatch imported;
    if (entry.collection != File{}) {
        notice = entry.detail.startsWith("Missing ") ? entry.detail : face.readSectionFile(entry.file, imported);
        if (notice.isEmpty() && target >= 0 && std::popcount((unsigned)imported.mask) != 1)
            notice = "Select Section for multiple layers";
        if (notice.isNotEmpty()) return repaint();
    }
    auto &s = entry.collection == File{} ? slots[k] : imported;
    EditState next;
    ProgramPanel panel;
    if (!face.layerCandidate(section, target, s, next, panel)) {
        notice = "Source unavailable in this Program";
        return repaint();
    }
    auto current = face.p.captureProgram();
    auto xml = AudioProcessor::getXmlFromBinary(current.data.getData(), (int)current.data.getSize());
    if (!xml || xml->getBoolAttribute("loading") || !valid())
        return;
    for (int i = 0; i < 7; ++i)
        xml->removeAttribute("sound" + String(i));
    next.save(*xml, face.p.libraryPaths());
    xml->setAttribute("artistPanel", String::toHexString(&panel, sizeof(panel), 0));
    xml->setAttribute("first", (int)panel.masks[0]);
    xml->setAttribute("second", (int)panel.masks[1]);
    xml->setAttribute("presetIndex", -1);
    AudioProcessor::copyXmlToBinary(*xml, current.data);
    if (preview) {
        auditioning = true;
        face.p.previewProgram(current);
        startTimerHz(15);
        return repaint();
    }
    close();
    const int address = k < Piano::partCapacity(section) ? (4 - section) * 512 + k : -1;
    face.presetResult(face.p.recallProgram(current, face.p.liveSlot.load(), face.p.bankHint.load(), address));
}
void partSelectionChanged() {
    if (page != parts)
        return;
    if (storing)
        cancelAudition();
    else
        choosePart(true);
}
String partStatus() const {
    if (notice.isNotEmpty())
        return notice;
    if (storing)
        return "Enter name / category, then select a slot";
    if (auditioning) {
        auto state = face.p.previewState.load();
        if (state == Piano::Preview::failed)
            return "Preview unavailable";
        if (state == Piano::Preview::ready)
            return "Preview active     /     Esc to cancel";
        return "Loading preview...";
    }
    return "Select a preset to audition, Enter to load";
}
