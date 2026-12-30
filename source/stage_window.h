// Editor coordinates are JUCE logical units. The host may apply an additional
// transform, so convert the usable desktop area to editor units only once.
static constexpr int scales[] = {75, 90, 100, 110, 125, 150, 175, 200};
static int windowHeight(int width) { return roundToInt(width * (672. / 1200.)); }
// Keep the exact dragged width, not the rounded percentage shown on the panel.
// Only the explicit save action writes it. A smaller host can still fit the
// editor to its own space without changing the preference for other windows.
static File windowSizeFile() {
#ifdef EMBER_PANEL_TEST
    static TemporaryFile isolated(".xml");
    return isolated.getFile();
#else
    return File::getSpecialLocation(File::userApplicationDataDirectory)
        .getChildFile("Ember Stage/Window Size.xml");
#endif
}
static int defaultWindowWidth() {
    const auto file = windowSizeFile();
    if (file.existsAsFile() && file.getSize() <= 4096) {
        auto xml = XmlDocument::parse(file);
        if (xml && xml->hasTagName("EmberWindow")) {
            const int width = xml->getIntAttribute("width");
            if (width >= 840 && width <= 2400 && xml->getStringAttribute("width") == String(width))
                return width;
        }
    }
    return 1200;
}
bool saveWindowSize() const {
    const auto file = windowSizeFile();
    XmlElement xml("EmberWindow");
    xml.setAttribute("width", jlimit(840, 2400, getWidth()));
    return file.getParentDirectory().createDirectory().wasOk() && xml.writeTo(file);
}
static int fitWindowWidth(Rectangle<float> space) {
    return jlimit(1, 2400, (int)std::floor(jmin(space.getWidth(), space.getHeight() * (1200.f / 672))));
}
int hostWidthLimit = 2400, pendingClip = 0, windowTick = 0;
int maxWindowWidth() { return jmin(hostWidthLimit, getConstrainer()->getMaximumWidth()); }

void applyWindowSpace(Rectangle<float> space) {
    const int width = fitWindowWidth(space);
    auto *limits = getConstrainer();
    if (limits->getMaximumWidth() != width) {
        const int minimum = jmin(840, width);
        limits->setSizeLimits(minimum, windowHeight(minimum), width, windowHeight(width));
        hostWidthLimit = 2400;
        pendingClip = 0;
        repaint();
    }
    if (getWidth() > width)
        setSize(width, windowHeight(width));
}
void updateWindowSpace() {
    if (getPeer() == nullptr || !isShowing())
        return;
    if (auto *display = Desktop::getInstance().getDisplays().getDisplayForRect(getScreenBounds())) {
        // Leave room for the floating window's frame and title bar.
        auto work = display->userBounds.reduced(8.f, 20.f);
        if (!work.isEmpty())
            applyWindowSpace(getLocalArea(nullptr, work).withZeroOrigin());
    }
}

// Some hosts clip their native child without reporting the smaller size
// back to the VST3 view. Wait for two stable observations before shrinking.
// Never constrain a host drag to its previous client size.
Rectangle<float> visibleEditorArea() const;
void reconcileWindow(Rectangle<float> visible) {
    const int width = fitWindowWidth(visible);
    if (width < getConstrainer()->getMinimumWidth() || width + 2 >= getWidth()) {
        pendingClip = 0;
        if (getWidth() > hostWidthLimit + 2) {
            hostWidthLimit = 2400;
            repaint();
        }
        return;
    }
    if (pendingClip == width) {
        pendingClip = 0;
        hostWidthLimit = width;
        setSize(width, windowHeight(width));
    } else {
        pendingClip = width;
    }
}
void checkWindowSize() {
    if (windowTick++ % 6 != 0 || !isShowing() || getPeer() == nullptr)
        return;
    updateWindowSpace();
    if (p.wrapperType == AudioProcessor::wrapperType_VST3)
        reconcileWindow(visibleEditorArea());
}
void stepWindowScale(int direction) {
    updateWindowSpace();
    const int current = getWidth();
    int target = direction > 0 ? maxWindowWidth() : jmin(current, 900);
    for (int scale : scales) {
        const int width = 12 * scale;
        if (direction > 0 && width > current + 1)
            target = jmin(target, width);
        if (direction < 0 && width < current - 1)
            target = jmax(target, width);
    }
    if (direction > 0 ? target <= current + 1 : target >= current)
        return;
    setSize(target, windowHeight(target));
    if (direction > 0 && getWidth() + 2 < target)
        hostWidthLimit = getWidth();
    if (p.wrapperType == AudioProcessor::wrapperType_Standalone)
        if (auto *window = getTopLevelComponent(); window->isOnDesktop()) {
            auto bounds = window->getBounds();
            window->setTopLeftPosition(bounds.constrainedWithin(window->getParentMonitorArea()).getPosition());
        }
}
