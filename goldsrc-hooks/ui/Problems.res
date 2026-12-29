"dodstudio_ui/Problems.res"
{
	"ProblemList"
	{
		"ControlName"		"RichText"
		"fieldName"		"ProblemList"
		"xpos"		"8"
		"ypos"		"6"
		"wide"		"520"
		"tall"		"168"
		"visible"		"1"
		"enabled"		"1"
		"helptext"		"What went wrong in this game: refused commands, settings and files that can't be used, damaged demos. A repeat is counted on its line. Kept until you close the game."
	}
	"ClearProblemsButton"
	{
		"ControlName"		"Button"
		"fieldName"		"ClearProblemsButton"
		"xpos"		"8"
		"ypos"		"180"
		"wide"		"64"
		"tall"		"24"
		"visible"		"1"
		"enabled"		"1"
		"labelText"		"Clear"
		"textAlignment"		"center"
		"Command"		"clear_problems"
		"helptext"		"Empty the list. The console keeps its lines."
	}
	"ProblemsHint"
	{
		"ControlName"		"Label"
		"fieldName"		"ProblemsHint"
		"xpos"		"80"
		"ypos"		"180"
		"wide"		"250"
		"tall"		"24"
		"visible"		"1"
		"enabled"		"1"
		"labelText"		"Newest on top. The console has them too."
		"textAlignment"		"west"
		"helptext"		"ds_ui_show_problems 1, on the Settings tab, also shows each one over the game for a few seconds, never in an HLAE or batch capture."
	}
}
