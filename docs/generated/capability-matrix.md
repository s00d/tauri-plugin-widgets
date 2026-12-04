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
| [`image.asset`](/elements/media#image) | full<sup>20</sup> | full<sup>21</sup> | full<sup>22</sup> | degraded<sup>23</sup> | degraded<sup>23</sup> |
| [`background.gradient`](/elements/style) | full<sup>24</sup> | full<sup>24</sup> | full<sup>25</sup> | full<sup>26</sup> | degraded<sup>27</sup> |
| [`canvas.path`](/elements/media#canvas) | full<sup>28</sup> | full<sup>28</sup> | full<sup>29</sup> | full<sup>30</sup> | degraded<sup>31</sup> |
| [`timer.live`](/elements/text#timer) | full<sup>32</sup> | full<sup>32</sup> | full<sup>10</sup> | full<sup>33</sup> | degraded<sup>34</sup> |
| [`config.entries`](/features/timelines) | full<sup>35</sup> | full<sup>35</sup> | full<sup>36</sup> | full<sup>37</sup> | degraded<sup>38</sup> |
| [`config.strings`](/features/dynamic-content#localized-strings-strings) | full | full | full | full | full |
| [`config.source`](/features/remote-data) | full<sup>39</sup> | full<sup>39</sup> | full<sup>40</sup> | full<sup>41</sup> | unsupported<sup>42</sup> |
| [`config.instance`](/features/instances) | full<sup>43</sup> | full<sup>43</sup> | full<sup>44</sup> | full<sup>45</sup> | full<sup>46</sup> |
| [`style.privacySensitive`](/elements/style) | full<sup>47</sup> | full<sup>47</sup> | unsupported<sup>48</sup> | unsupported<sup>49</sup> | unsupported<sup>50</sup> |
| [`style.accessibilityLabel`](/elements/style) | full | full | full<sup>51</sup> | full<sup>52</sup> | unsupported |
| [`style.bind`](/elements/style) | full | full | full | full | full |
| [`style.when`](/elements/style) | full<sup>53</sup> | full<sup>53</sup> | full<sup>53</sup> | full<sup>53</sup> | full<sup>53</sup> |
| [`style.transition`](/elements/style) | full<sup>54</sup> | full<sup>54</sup> | unsupported<sup>55</sup> | full<sup>56</sup> | unsupported<sup>57</sup> |
| [`config.state`](/features/interactive#local-state-state-set) | full<sup>58</sup> | full<sup>58</sup> | full<sup>59</sup> | full<sup>60</sup> | degraded<sup>61</sup> |
| [`activity`](/features/live-activities) | full<sup>62</sup> | degraded<sup>63</sup> | full<sup>64</sup> | degraded<sup>65</sup> | degraded<sup>65</sup> |
| [`activity.template`](/features/live-activities) | full<sup>66</sup> | full<sup>66</sup> | full<sup>66</sup> | full<sup>66</sup> | full<sup>66</sup> |
| [`activity.island`](/features/dynamic-island) | full<sup>67</sup> | full<sup>68</sup> | unsupported<sup>69</sup> | full<sup>70</sup> | full<sup>71</sup> |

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
20. asset catalog of the extension (init-ios --asset)
21. asset catalog of the extension (init-macos --asset)
22. app drawable of that name (lowercase, - → _)
23. no bundle: draws data / url instead
24. linear/radial/angular SwiftUI
25. baked bitmap at LocalSize / frame
26. linear/radial/angular CSS/SVG
27. rasterized PNG backgroundImage when rasterize enabled
28. SVG path grammar
29. PathParser full SVG path
30. SVG path
31. rasterized via SVG
32. Text(..., .timer)
33. JS interval
34. provider pushes UpdateWidget ~1/min
35. WidgetKit timeline entries
36. inexact alarm redraw (may run late in Doze)
37. renderer timer
38. card rebuilt by the host while the app runs
39. fetched in the timeline (8 s budget)
40. fetched on redraw, alarm when due
41. fetched while the window is open
42. board cannot fetch; push setWidgetData from the app
43. Edit Widget choice (TauriInstanceIntent)
44. appWidgetId
45. window instance / label
46. Widgets Board id
47. .privacySensitive()
48. no home-screen redaction
49. data-privacy-sensitive attribute only
50. no redaction
51. Glance semantics contentDescription
52. aria-label
53. evaluated before rendering
54. contentTransition(.numericText()) / .transition
55. ignored (Glance has no content transitions)
56. animation when the content changes
57. ignored (Adaptive Cards)
58. set taps run an AppIntent in the extension (iOS 17 / macOS 14)
59. set taps handled by the widget's broadcast receiver
60. set taps handled by the widget window
61. Widgets Board shows the state; set taps are not handled
62. Live Activity + Dynamic Island (iOS 16.2+)
63. island pill at the notch (default) or corner window; no Lock Screen
64. ongoing notification; Live Update chip on Android 16
65. top-centre island pill (default) or corner window; no Lock Screen
66. layout stored on the device, data-only updates
67. Dynamic Island compact / minimal / expanded regions
68. pill around the notch, under the menu bar without one; hover expands
69. no island; the Live Update chip shows shortCriticalText
70. top-centre pill: X11 dock window, Wayland layer-shell overlay
71. top-centre topmost pill, no taskbar button, no focus steal
