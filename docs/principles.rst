Principles — palette
====================

:Status: Maintained
:Date: 2026-12-12

A project's rules apply alike wherever palette checks the project
-----------------------------------------------------------------

The rules and modules a project adds run the same way in the server an agent
writes through and in the project's own build check, so a document the server
accepts is one the build accepts. A rule compiled into one binary and not the
other is ruled out.

Code a project supplies runs only with the user's consent
---------------------------------------------------------

palette is shipped to people who open repositories they did not write. A
project's executable module runs only for a project and module the user has
allowed; without that consent palette runs none and says so. Reading a
repository never runs its code.

The templates define the document families
------------------------------------------

Each family's template is the schema its documents follow, and the lint checks
every document against it. A rule about a family's shape lives in its
template, not in a separate list.
