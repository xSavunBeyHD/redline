#ifndef LARP_VIEW_HEAP_LAYOUT_INCLUDED
#define LARP_VIEW_HEAP_LAYOUT_INCLUDED

// The build supplies the descriptor count for each installed variant.
// Match descriptor::host::title_end and its reserved single and staged regions.
#ifndef LARP_VIEW_HEAP_SIZE
#define LARP_VIEW_HEAP_SIZE 1000000u
#endif
static const uint NULL_SLOT = LARP_VIEW_HEAP_SIZE - 1u;
static const uint TITLE_LIMIT = NULL_SLOT - 1u - (1u << 17u) - (1u << 18u);
static const uint HEAP_VIEW_SLOT = TITLE_LIMIT + 1u;
// +1 = loop_report_slot, +2 = mesh_report_slot, +3 = windows_slot (larp_shader::emit::windows_slot).
static const uint WINDOWS_SLOT = HEAP_VIEW_SLOT + 3u;

#endif
