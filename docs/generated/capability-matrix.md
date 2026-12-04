# Capability matrix (element × platform)

Table is authored in `src/capabilities.rs`; this page embeds it automatically.

### Element lists

**Core** (`CORE_ELEMENTS` in `src/snapshot.rs`): [`vstack`](/elements/layout#vstack), [`hstack`](/elements/layout#hstack), [`zstack`](/elements/layout#zstack), [`container`](/elements/layout#container), [`grid`](/elements/layout#grid), [`text`](/elements/text#text), [`image`](/elements/media#image), [`spacer`](/elements/spacing#spacer), [`divider`](/elements/spacing#divider), [`progress`](/elements/data#progress), [`button`](/elements/interactive#button), [`link`](/elements/interactive#link), [`shape`](/elements/media#shape)

**Extended** (`EXTENDED_ELEMENTS`): [`gauge`](/elements/data#gauge), [`toggle`](/elements/interactive#toggle), [`date`](/elements/text#date), [`chart`](/elements/data#chart), [`list`](/elements/data#list), [`timer`](/elements/text#timer), [`canvas`](/elements/media#canvas), [`label`](/elements/text#label)

### Core

| Element | iOS | macOS | Android | Desktop | Windows |
|---------|-----|-------|---------|---------|----------|
| [`vstack`](/elements/layout#vstack) | full | full | full | full | full<sup>1</sup> |
| [`hstack`](/elements/layout#hstack) | full | full | full | full | full<sup>1</sup> |
| [`zstack`](/elements/layout#zstack) | full | full | full | full | degraded<sup>2</sup> |
| [`container`](/elements/layout#container) | full | full | full | full | full<sup>1</sup> |
| [`grid`](/elements/layout#grid) | full | full | full | full | full<sup>1</sup> |
| [`text`](/elements/text#text) | full | full | full | full | full<sup>1</sup> |
| [`image`](/elements/media#image) | full | full | full<sup>3</sup> | full | full<sup>4</sup> |
| [`spacer`](/elements/spacing#spacer) | full | full | full | full | full<sup>1</sup> |
| [`divider`](/elements/spacing#divider) | full | full | full | full | full<sup>1</sup> |
| [`progress`](/elements/data#progress) | full | full | full | full | full<sup>1</sup> |
| [`button`](/elements/interactive#button) | full | full | full | full | full<sup>1</sup> |
| [`link`](/elements/interactive#link) | full | full | full | full | full<sup>1</sup> |
| [`shape`](/elements/media#shape) | full | full | full | full | degraded<sup>5</sup> |

### Extended

| Element | iOS | macOS | Android | Desktop | Windows |
|---------|-----|-------|---------|---------|----------|
| [`gauge`](/elements/data#gauge) | full | full | full | full | degraded<sup>5</sup> |
| [`toggle`](/elements/interactive#toggle) | full | full | full | full | full<sup>1</sup> |
| [`date`](/elements/text#date) | full | full | full | full | full<sup>1</sup> |
| [`chart`](/elements/data#chart) | full | full | full<sup>6</sup> | full<sup>7</sup> | degraded<sup>5</sup> |
| [`list`](/elements/data#list) | full | full | full<sup>8</sup> | full | degraded<sup>9</sup> |
| [`timer`](/elements/text#timer) | full | full | full<sup>10</sup> | full<sup>11</sup> | degraded<sup>12</sup> |
| [`canvas`](/elements/media#canvas) | full | full | degraded<sup>13</sup> | full<sup>7</sup> | degraded<sup>5</sup> |
| [`label`](/elements/text#label) | full | full | full | full | full<sup>1</sup> |

### Feature notes

| Feature | iOS | macOS | Android | Desktop | Windows |
|---------|-----|-------|---------|---------|----------|
| [`image.url`](/elements/media#image) | full<sup>14</sup> | full<sup>14</sup> | full<sup>15</sup> | full | full<sup>16</sup> |
| [`image.systemName`](/elements/media#image) | full<sup>17</sup> | full<sup>17</sup> | degraded<sup>18</sup> | degraded<sup>18</sup> | degraded<sup>19</sup> |
| [`image.asset`](/elements/media#image) | full<sup>20</sup> | full<sup>21</sup> | full<sup>22</sup> | full<sup>23</sup> | full<sup>24</sup> |
| [`background.gradient`](/elements/style) | full<sup>25</sup> | full<sup>25</sup> | full<sup>26</sup> | full<sup>27</sup> | degraded<sup>28</sup> |
| [`canvas.path`](/elements/media#canvas) | full<sup>29</sup> | full<sup>29</sup> | full<sup>30</sup> | full<sup>31</sup> | degraded<sup>32</sup> |
| [`timer.live`](/elements/text#timer) | full<sup>33</sup> | full<sup>33</sup> | full<sup>10</sup> | full<sup>34</sup> | degraded<sup>35</sup> |
| [`config.entries`](/features/timelines) | full<sup>36</sup> | full<sup>36</sup> | full<sup>37</sup> | full<sup>38</sup> | degraded<sup>39</sup> |
| [`config.strings`](/features/dynamic-content#localized-strings-strings) | full | full | full | full | full |
| [`config.source`](/features/remote-data) | full<sup>40</sup> | full<sup>40</sup> | full<sup>41</sup> | full<sup>42</sup> | unsupported<sup>43</sup> |
| [`config.instance`](/features/instances) | full<sup>44</sup> | full<sup>44</sup> | full<sup>45</sup> | full<sup>46</sup> | full<sup>47</sup> |
| [`style.privacySensitive`](/elements/style) | full<sup>48</sup> | full<sup>48</sup> | unsupported<sup>49</sup> | unsupported<sup>50</sup> | unsupported<sup>51</sup> |
| [`style.accessibilityLabel`](/elements/style) | full | full | full<sup>52</sup> | full<sup>53</sup> | unsupported |
| [`style.bind`](/elements/style) | full | full | full | full | full |
| [`style.when`](/elements/style) | full<sup>54</sup> | full<sup>54</sup> | full<sup>54</sup> | full<sup>54</sup> | full<sup>54</sup> |
| [`style.transition`](/elements/style) | full<sup>55</sup> | full<sup>55</sup> | unsupported<sup>56</sup> | full<sup>57</sup> | unsupported<sup>58</sup> |
| [`config.state`](/features/interactive#local-state-state-set) | full<sup>59</sup> | full<sup>59</sup> | full<sup>60</sup> | full<sup>61</sup> | degraded<sup>62</sup> |
| [`activity`](/features/live-activities) | full<sup>63</sup> | degraded<sup>64</sup> | full<sup>65</sup> | degraded<sup>66</sup> | degraded<sup>66</sup> |
| [`activity.template`](/features/live-activities) | full<sup>67</sup> | full<sup>67</sup> | full<sup>67</sup> | full<sup>67</sup> | full<sup>67</sup> |
| [`activity.island`](/features/dynamic-island) | full<sup>68</sup> | full<sup>69</sup> | unsupported<sup>70</sup> | full<sup>71</sup> | full<sup>72</sup> |
| [`surface.controls`](/features/controls-quick-actions) | full<sup>73</sup> | full<sup>74</sup> | degraded<sup>75</sup> | unsupported<sup>76</sup> | unsupported<sup>76</sup> |
| [`surface.controlsConfigurable`](/features/controls-quick-actions) | full<sup>77</sup> | full<sup>77</sup> | unsupported<sup>78</sup> | unsupported | unsupported |
| [`surface.quickActions`](/features/controls-quick-actions) | full<sup>79</sup> | full<sup>80</sup> | full<sup>81</sup> | degraded<sup>82</sup> | full<sup>83</sup> |
| [`surface.quickActionsStatic`](/features/controls-quick-actions) | full<sup>84</sup> | full<sup>85</sup> | degraded<sup>86</sup> | degraded<sup>87</sup> | degraded<sup>88</sup> |
| [`surface.dockMenu`](/features/controls-quick-actions) | unsupported | full<sup>89</sup> | unsupported | unsupported | unsupported |
| [`surface.jumpList`](/features/controls-quick-actions) | unsupported | unsupported | unsupported | unsupported | full<sup>90</sup> |

### Choosing a surface set

Pick the platforms you ship, then stay in the **full** set for that profile. Degraded cells still render, but check the [Notes](#notes) and element pages.

#### Apple only

Platforms: **iOS + macOS**.

- **Full core:** [`vstack`](/elements/layout#vstack), [`hstack`](/elements/layout#hstack), [`zstack`](/elements/layout#zstack), [`container`](/elements/layout#container), [`grid`](/elements/layout#grid), [`text`](/elements/text#text), [`image`](/elements/media#image), [`spacer`](/elements/spacing#spacer), [`divider`](/elements/spacing#divider), [`progress`](/elements/data#progress), [`button`](/elements/interactive#button), [`link`](/elements/interactive#link), [`shape`](/elements/media#shape)
- **Full extended:** [`gauge`](/elements/data#gauge), [`toggle`](/elements/interactive#toggle), [`date`](/elements/text#date), [`chart`](/elements/data#chart), [`list`](/elements/data#list), [`timer`](/elements/text#timer), [`canvas`](/elements/media#canvas), [`label`](/elements/text#label)

#### Apple + Android

Platforms: **iOS + macOS + Android**.

- **Full core:** [`vstack`](/elements/layout#vstack), [`hstack`](/elements/layout#hstack), [`zstack`](/elements/layout#zstack), [`container`](/elements/layout#container), [`grid`](/elements/layout#grid), [`text`](/elements/text#text), [`image`](/elements/media#image), [`spacer`](/elements/spacing#spacer), [`divider`](/elements/spacing#divider), [`progress`](/elements/data#progress), [`button`](/elements/interactive#button), [`link`](/elements/interactive#link), [`shape`](/elements/media#shape)
- **Full extended:** [`gauge`](/elements/data#gauge), [`toggle`](/elements/interactive#toggle), [`date`](/elements/text#date), [`chart`](/elements/data#chart), [`list`](/elements/data#list), [`timer`](/elements/text#timer), [`label`](/elements/text#label)
- **Extended with degraded/unsupported cells:** [`canvas`](/elements/media#canvas)

#### All five matrix columns

Platforms: **iOS + macOS + Android + Desktop + Windows**.

- **Full core:** [`vstack`](/elements/layout#vstack), [`hstack`](/elements/layout#hstack), [`container`](/elements/layout#container), [`grid`](/elements/layout#grid), [`text`](/elements/text#text), [`image`](/elements/media#image), [`spacer`](/elements/spacing#spacer), [`divider`](/elements/spacing#divider), [`progress`](/elements/data#progress), [`button`](/elements/interactive#button), [`link`](/elements/interactive#link)
- **Core with degraded/unsupported cells:** [`zstack`](/elements/layout#zstack), [`shape`](/elements/media#shape)
- **Full extended:** [`toggle`](/elements/interactive#toggle), [`date`](/elements/text#date), [`label`](/elements/text#label)
- **Extended with degraded/unsupported cells:** [`gauge`](/elements/data#gauge), [`chart`](/elements/data#chart), [`list`](/elements/data#list), [`timer`](/elements/text#timer), [`canvas`](/elements/media#canvas)


### Notes

1. Adaptive Cards 1.5
2. rasterized PNG overlay when possible; else flattened Container
3. url via localPath preprocess; see image.systemName
4. url/data URI; see image.systemName
5. rasterized PNG
6. bitmap bar/line/area/pie
7. SVG
8. Column chunking; soft cap ~50 items
9. Adaptive Cards Table
10. Chronometer via AndroidRemoteViews
11. setInterval
12. provider minute push + static TextBlock
13. bitmap canvas (full SVG path via PathParser)
14. host prefetch to data URI on setWidgetConfig
15. preprocess to localPath on setWidgetConfig
16. Adaptive Cards Image.url
17. SF Symbols
18. SF→Material / emoji map (not SF Symbols)
19. emoji TextBlock by default; glyph PNG Image with feature rasterize
20. asset catalog of the extension (init-ios --asset), then the image store
21. asset catalog of the extension (init-macos --asset), then the image store
22. app drawable of that name (lowercase, - → _), then the image store
23. image store key (preloadImages); no app bundle
24. image store key (preloadImages; inlined on the Widgets Board); no app bundle
25. linear/radial/angular SwiftUI
26. baked bitmap at LocalSize / frame
27. linear/radial/angular CSS/SVG
28. rasterized PNG backgroundImage when rasterize enabled
29. SVG path grammar
30. PathParser full SVG path
31. SVG path
32. rasterized via SVG
33. Text(..., .timer)
34. JS interval
35. provider pushes UpdateWidget ~1/min
36. WidgetKit timeline entries
37. inexact alarm redraw (may run late in Doze)
38. renderer timer
39. card rebuilt by the host while the app runs
40. fetched in the timeline (8 s budget)
41. fetched on redraw, alarm when due
42. fetched while the window is open
43. board cannot fetch; push setWidgetData from the app
44. Edit Widget choice (TauriInstanceIntent)
45. appWidgetId
46. window instance / label
47. Widgets Board id
48. .privacySensitive()
49. no home-screen redaction
50. data-privacy-sensitive attribute only
51. no redaction
52. Glance semantics contentDescription
53. aria-label
54. evaluated before rendering
55. contentTransition(.numericText()) / .transition
56. ignored (Glance has no content transitions)
57. animation when the content changes
58. ignored (Adaptive Cards)
59. set taps run an AppIntent in the extension (iOS 17 / macOS 14)
60. set taps handled by the widget's broadcast receiver
61. set taps handled by the widget window
62. Widgets Board shows the state; set taps are not handled
63. Live Activity + Dynamic Island (iOS 16.2+)
64. island pill at the notch (default) or corner window; no Lock Screen
65. ongoing notification; Live Update chip on Android 16
66. top-centre island pill (default) or corner window; no Lock Screen
67. layout stored on the device, data-only updates
68. Dynamic Island compact / minimal / expanded regions
69. pill around the notch, under the menu bar without one; hover expands
70. no island; the Live Update chip shows shortCriticalText
71. top-centre pill: X11 dock window, Wayland layer-shell overlay
72. top-centre topmost pill, no taskbar button, no focus steal
73. iOS 18+: Control Center, Lock Screen, Action button
74. macOS 26+: Control Center, menu bar
75. Quick Settings tiles: 4 slots, 2 recommended
76. no third-party quick-settings API
77. instance picker (AppIntentControlConfiguration)
78. no per-tile configuration
79. Home Screen quick actions
80. Dock menu
81. app shortcuts (4 shown)
82. tray-menu helper and `handle_args` only
83. jump-list tasks (10 shown)
84. Info.plist UIApplicationShortcutItems
85. Dock menu from the manifest at start
86. published as dynamic on first run
87. `.desktop` Actions printed by init
88. jump list from the manifest at start
89. applicationDockMenu
90. taskbar jump-list tasks
