/* SPDX-License-Identifier: MIT
 * 例：ptydrive.exe "cmd.exe" 6563686f206f6b0d 1b5b410d 657869740d */
#include "ptydrive.h"
int wmain(int argc, WCHAR **argv)
{
    if (argc<2) return 1;
    return drive(argv[1],argc-2,argv+2,TRUE);
}
