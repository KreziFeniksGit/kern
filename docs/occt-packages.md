# Every OCCT package (tag V7_8_1), with its lines of code

Generated from the source. `needs` = toolkits this one links to.

## FoundationClasses

### TKernel - 172641 lines
Resource 79403, OSD 19799, Standard 18027, NCollection 17213, Message 7335, Units 6434, TCollection 5334, FSD 4722, Storage 4396, Quantity 3764, TColStd 3683, UnitsAPI 1405, UnitsMethods 325, Plugin 252, FlexLexer 220, StdFail 185, TShort 144

### TKMath - 134464 lines
needs: TKernel
math 25011, PLib 21035, gp 19680, Expr 11254, BSplCLib 9853, Poly 7941, Bnd 7145, BVH 6427, Convert 5984, ExprIntrp 5903, BSplSLib 4708, ElCLib 2563, ElSLib 2270, TColgp 1534, CSLib 1393, TopLoc 1205, Precision 337, GeomAbs 221

## ModelingData

### TKG2d - 17984 lines
needs: TKernel TKMath
Geom2d 11142, Adaptor2d 1904, LProp 1360, Geom2dAdaptor 1342, Geom2dLProp 1206, Geom2dEvaluator 742, TColGeom2d 288

### TKG3d - 49643 lines
needs: TKMath TKernel TKG2d
Geom 27772, Adaptor3d 6850, GeomAdaptor 4747, GProp 2888, AdvApprox 2382, GeomEvaluator 2323, GeomLProp 1004, LProp3d 805, TopAbs 454, TColGeom 418

### TKGeomBase - 193748 lines
needs: TKernel TKMath TKG2d TKG3d
AdvApp2Var 58748, Extrema 26811, ProjLib 13246, AppDef 10111, Approx 9870, GeomConvert 9084, AppCont 8207, IntAna 7433, GeomLib 6973, AppParCurves 6352, GCPnts 5130, gce 5119, BndLib 5045, Geom2dConvert 4219, GeomTools 3518, GC 3140, FEmTool 3065, GCE2d 2316, IntAna2d 2013, CPnts 1822, Hermit 978, GeomProjLib 548

### TKBRep - 38546 lines
needs: TKMath TKernel TKG2d TKG3d TKGeomBase
BRepTools 11305, BRep 8936, BinTools 7384, TopoDS 3504, TopTools 2931, BRepAdaptor 2607, BRepLProp 1007, TopExp 872

## ModelingAlgorithms

### TKGeomAlgo - 204176 lines
needs: TKernel TKMath TKG3d TKG2d TKGeomBase TKBRep
IntPatch 38064, GeomFill 30031, Geom2dGcc 14794, GccAna 14334, IntCurve 10102, GeomInt 8907, IntWalk 7838, IntPolyh 6833, GeomPlate 6642, IntCurveSurface 6453, GeomAPI 6205, Law 5874, Intf 5642, Plate 4536, FairCurve 4312, ApproxInt 3972, Geom2dHatch 3952, IntSurf 3022, Geom2dAPI 2982, Geom2dInt 2395, IntRes2d 1917, IntStart 1836, LocalAnalysis 1759, NLPlate 1590, IntImp 1523, HatchGen 1449, IntImpParGen 1313, AppBlend 1298, TopTrans 1160, TopClass 1022, Hatch 930, GccInt 843, GccEnt 646

### TKTopAlgo - 84763 lines
needs: TKMath TKernel TKG2d TKG3d TKGeomBase TKBRep TKGeomAlgo
BRepBuilderAPI 14117, BRepLib 13140, BRepExtrema 7826, Bisector 7337, BRepCheck 7303, BRepGProp 7227, MAT2d 6395, BRepApprox 5166, MAT 3873, BRepClass3d 3303, BRepClass 2142, BRepTopAdaptor 2093, BRepMAT2d 1806, BRepBndLib 1439, IntCurvesFace 1123, BRepIntCurveSurface 473

### TKPrim - 13956 lines
needs: TKBRep TKernel TKMath TKG2d TKGeomBase TKG3d TKTopAlgo
BRepPrim 5111, BRepSweep 4258, BRepPrimAPI 3646, Sweep 763, BRepPreviewAPI 178

### TKBO - 71469 lines
needs: TKBRep TKTopAlgo TKMath TKernel TKG2d TKG3d TKGeomAlgo TKGeomBase TKPrim TKShHealing
BOPAlgo 33318, IntTools 18185, BOPDS 8950, BOPTools 7937, BRepAlgoAPI 3079

### TKBool - 138129 lines
needs: TKBRep TKTopAlgo TKMath TKernel TKPrim TKG2d TKG3d TKShHealing TKGeomBase TKGeomAlgo TKBO
TopOpeBRepBuild 36843, BRepFill 32866, TopOpeBRepDS 23246, TopOpeBRep 20951, TopOpeBRepTool 19357, BRepAlgo 4449, BRepProj 417

### TKHLR - 42024 lines
needs: TKBRep TKernel TKMath TKGeomBase TKG2d TKG3d TKGeomAlgo TKTopAlgo
HLRBRep 24175, Contap 7149, HLRAlgo 5958, HLRTopoBRep 2831, Intrv 1129, TopBas 356, TopCnx 225, HLRAppli 201

### TKFillet - 89608 lines
needs: TKBRep TKernel TKMath TKGeomBase TKGeomAlgo TKG2d TKTopAlgo TKG3d TKBool TKShHealing TKBO
ChFi3d 31612, BRepBlend 15561, BlendFunc 15034, ChFiDS 6821, Blend 6328, ChFi2d 5101, ChFiKPart 5066, BRepFilletAPI 2690, FilletSurf 1395

### TKOffset - 44521 lines
needs: TKFillet TKBRep TKTopAlgo TKMath TKernel TKGeomBase TKG2d TKG3d TKGeomAlgo TKShHealing TKBO TKPrim TKBool
BRepOffset 28499, BRepOffsetAPI 7908, BiTgte 4083, Draft 4031

### TKFeat - 30836 lines
needs: TKBRep TKTopAlgo TKGeomAlgo TKMath TKernel TKGeomBase TKPrim TKG2d TKBO TKG3d TKBool TKShHealing
LocOpe 15613, BRepFeat 15223

### TKMesh - 22180 lines
needs: TKernel TKMath TKBRep TKTopAlgo TKShHealing TKGeomBase TKG3d TKG2d
BRepMesh 18711, IMeshData 1210, IMeshTools 1198, BRepMeshData 1061

### TKXMesh - 80 lines
needs: TKBRep TKMath TKernel TKG2d TKG3d TKMesh
XBRepMesh 80

### TKShHealing - 79205 lines
needs: TKBRep TKernel TKMath TKG2d TKTopAlgo TKG3d TKGeomBase TKGeomAlgo
ShapeFix 27331, ShapeAnalysis 17519, ShapeUpgrade 15629, ShapeCustom 5635, ShapeConstruct 4099, ShapeExtend 3508, ShapeProcess 2666, ShapeBuild 1497, ShapeAlgo 1062, ShapeProcessAPI 259

## Visualization

### TKService - 63096 lines
needs: TKernel TKMath
Graphic3d 36352, Aspect 6745, Image 6362, Font 5720, Media 3147, WNT 2023, Wasm 1012, Xw 877, Cocoa 858

### TKV3d - 110753 lines
needs: TKBRep TKMath TKernel TKService TKShHealing TKTopAlgo TKG2d TKG3d TKGeomBase TKMesh TKGeomAlgo TKHLR
AIS 32575, PrsDim 17884, SelectMgr 15197, V3d 9452, StdPrs 8847, DsgPrs 7598, Select3D 7023, Prs3d 6513, PrsMgr 2799, StdSelect 2382, SelectBasics 483

### TKOpenGl - 64906 lines
needs: TKernel TKService TKMath
OpenGl 64906

### TKOpenGles - 64906 lines
needs: TKernel TKService TKMath
OpenGl 64906

### TKMeshVS - 10969 lines
needs: TKV3d TKMath TKService TKernel TKG3d TKG2d
MeshVS 10969

### TKIVtk - 5362 lines
needs: TKernel TKBRep TKG2d TKG3d TKGeomAlgo TKGeomBase TKMath TKMesh TKService TKTopAlgo TKV3d
IVtkTools 2148, IVtkOCC 1880, IVtk 694, IVtkVTK 640

### TKD3DHost - 1340 lines
needs: TKernel TKService TKMath TKV3d TKOpenGl
D3DHost 1340

## ApplicationFramework

### TKCDF - 15270 lines
needs: TKernel
LDOM 7011, CDM 2817, PCDM 2699, CDF 2482, UTL 261

### TKLCAF - 34458 lines
needs: TKCDF TKernel
TDataStd 14405, TDF 10711, TDocStd 5798, TFunction 3461, AppStdL 83

### TKCAF - 19853 lines
needs: TKernel TKGeomBase TKBRep TKTopAlgo TKMath TKG2d TKG3d TKCDF TKLCAF TKBO
TNaming 14509, TDataXtd 5261, AppStd 83

### TKBinL - 10299 lines
needs: TKCDF TKernel TKLCAF
BinMDataStd 4110, BinObjMgt 2163, BinLDrivers 2093, BinMDF 1050, BinMFunction 656, BinMDocStd 227

### TKXmlL - 11336 lines
needs: TKCDF TKernel TKMath TKLCAF
XmlMDataStd 5778, XmlLDrivers 1558, XmlObjMgt 1502, XmlMDF 1370, XmlMFunction 875, XmlMDocStd 253

### TKBin - 3123 lines
needs: TKBRep TKMath TKernel TKG2d TKG3d TKCAF TKCDF TKLCAF TKBinL
BinMDataXtd 1434, BinMNaming 1048, BinDrivers 641

### TKXml - 3677 lines
needs: TKCDF TKernel TKMath TKBRep TKG2d TKGeomBase TKG3d TKLCAF TKCAF TKXmlL
XmlMDataXtd 1940, XmlMNaming 1348, XmlDrivers 389

### TKStdL - 3869 lines
needs: TKernel TKCDF TKLCAF
StdLPersistent 2537, StdObjMgt 868, StdLDrivers 464

### TKStd - 11065 lines
needs: TKernel TKCDF TKCAF TKLCAF TKBRep TKMath TKG2d TKG3d TKStdL
ShapePersistent 6345, StdStorage 2197, StdPersistent 1246, StdObject 1108, StdDrivers 169

### TKTObj - 8332 lines
needs: TKCDF TKernel TKMath TKLCAF
TObj 8332

### TKBinTObj - 1250 lines
needs: TKCDF TKernel TKTObj TKMath TKLCAF TKBinL
BinTObjDrivers 1250

### TKXmlTObj - 1280 lines
needs: TKCDF TKernel TKTObj TKMath TKLCAF TKXmlL
XmlTObjDrivers 1280

### TKVCAF - 5546 lines
needs: TKernel TKGeomBase TKBRep TKTopAlgo TKMath TKService TKG2d TKG3d TKCDF TKLCAF TKBO TKCAF TKV3d
TPrsStd 5546

## DataExchange

### TKDE - 2170 lines
needs: TKernel
DE 2170

### TKXSBase - 68938 lines
needs: TKBRep TKernel TKMath TKG2d TKG3d TKTopAlgo TKGeomBase TKShHealing
IFSelect 25406, Interface 16987, Transfer 9439, XSControl 7535, MoniTool 4242, TransferBRep 2205, IFGraph 1839, XSAlgo 1035, LibCtl 250

### TKDESTEP - 354021 lines
needs: TKDE TKBRep TKernel TKMath TKXSBase TKTopAlgo TKG2d TKCAF TKCDF TKLCAF TKG3d TKXCAF TKShHealing TKGeomBase TKGeomAlgo
RWStepAP214 30024, StepBasic 20804, RWStepBasic 20077, RWStepKinematics 17531, RWStepGeom 17364, StepVisual 17256, RWStepVisual 16196, RWStepShape 15828, STEPCAFControl 14016, StepGeom 13625, StepShape 13356, StepKinematics 12783, StepData 12270, RWStepRepr 10969, StepRepr 10026, StepFEA 9851, RWStepFEA 9705, RWStepDimTol 9681, StepAP214 9503, StepToTopoDS 7999, StepDimTol 7343, STEPConstruct 7203, StepElement 6455, STEPControl 6153, GeomToStep 5772, TopoDSToStep 5734, StepFile 5239, StepAP203 3751, RWStepElement 2881, StepToGeom 2678, STEPSelections 2156, RWStepAP203 2133, StepAP209 1748, StepSelect 1140, RWHeaderSection 1107, APIHeaderSection 914, StepAP242 840, HeaderSection 683, RWStepAP242 631, STEPEdit 596

### TKDEIGES - 134149 lines
needs: TKBRep TKDE TKernel TKMath TKTopAlgo TKShHealing TKXSBase TKGeomBase TKGeomAlgo TKBool TKPrim TKCDF TKLCAF TKG2d TKG3d TKXCAF
IGESGeom 15707, IGESSolid 14227, IGESDimen 13978, IGESData 13877, IGESAppli 10814, IGESToBRep 10593, IGESDraw 10229, IGESSelect 9320, IGESBasic 8265, IGESGraph 7630, IGESDefs 5431, GeomToIGES 2978, IGESCAFControl 2572, BRepToIGES 2246, IGESControl 2188, IGESFile 1297, IGESConvGeom 1072, BRepToIGESBRep 1054, Geom2dToIGES 671

### TKDESTL - 2208 lines
needs: TKDE TKernel TKMath TKBRep TKG2d TKG3d TKTopAlgo TKLCAF TKXCAF
RWStl 1851, StlAPI 357

### TKDEVRML - 22957 lines
needs: TKBRep TKDE TKTopAlgo TKMath TKGeomBase TKernel TKPrim TKG2d TKG3d TKMesh TKHLR TKRWMesh TKService TKGeomAlgo TKV3d TKLCAF TKXCAF TKXSBase
VrmlData 9426, Vrml 7984, VrmlConverter 4712, VrmlAPI 835

### TKDECascade - 1481 lines
needs: TKBin TKBinL TKBinTObj TKBinXCAF TKBRep TKStd TKXml TKXmlL TKXmlTObj TKXmlXCAF TKDE TKernel TKMath TKLCAF TKXCAF TKStdL TKCDF
DEXCAFCascade 741, DEBRepCascade 740

### TKDEOBJ - 4277 lines
needs: TKernel TKMath TKMesh TKXCAF TKLCAF TKV3d TKBRep TKG3d TKDE TKService TKRWMesh
RWObj 4277

### TKDEGLTF - 9381 lines
needs: TKernel TKMath TKMesh TKXCAF TKLCAF TKV3d TKBRep TKG3d TKDE TKService TKRWMesh
RWGltf 9381

### TKDEPLY - 1573 lines
needs: TKernel TKMath TKMesh TKXCAF TKLCAF TKV3d TKBRep TKG3d TKDE TKService TKRWMesh
RWPly 1573

### TKXCAF - 26820 lines
needs: TKBRep TKernel TKMath TKService TKG2d TKTopAlgo TKV3d TKCDF TKLCAF TKG3d TKCAF TKVCAF
XCAFDoc 20827, XCAFDimTolObjects 3149, XCAFPrs 2203, XCAFView 323, XCAFNoteObjects 179, XCAFApp 139

### TKXmlXCAF - 3308 lines
needs: TKXmlL TKBRep TKCDF TKMath TKernel TKService TKG2d TKGeomBase TKCAF TKG3d TKLCAF TKXCAF TKXml
XmlMXCAFDoc 2963, XmlXCAFDrivers 345

### TKBinXCAF - 2913 lines
needs: TKBRep TKXCAF TKMath TKService TKernel TKBinL TKG2d TKCAF TKCDF TKG3d TKLCAF TKBin
BinMXCAFDoc 2578, BinXCAFDrivers 335

### TKRWMesh - 2798 lines
needs: TKernel TKMath TKMesh TKXCAF TKLCAF TKV3d TKBRep TKG3d TKDE TKService
RWMesh 2798

## DETools

### TKExpress - 5591 lines
needs: TKernel
Express 5591

### ExpToCasExe - 0 lines
needs: TKernel TKExpress


## Draw

### TKDraw - 28098 lines
needs: TKernel TKG2d TKGeomBase TKG3d TKMath TKBRep TKGeomAlgo TKShHealing TKMesh TKService TKHLR TKTopAlgo
Draw 17050, DrawTrSurf 5955, DBRep 5093

### TKTopTest - 47164 lines
needs: TKBRep TKGeomAlgo TKTopAlgo TKernel TKMath TKBO TKG2d TKG3d TKDraw TKHLR TKGeomBase TKMesh TKService TKV3d TKFillet TKPrim TKBool TKOffset TKFeat TKShHealing
BRepTest 15689, BOPTest 8632, GeomliteTest 6073, GeometryTest 6059, SWDRAW 5492, MeshTest 2874, HLRTest 1988, DrawFairCurve 357

### TKOpenGlTest - 884 lines
needs: TKernel TKMath TKDraw TKOpenGl TKService TKV3d TKViewerTest
OpenGlTest 884

### TKOpenGlesTest - 884 lines
needs: TKernel TKMath TKDraw TKOpenGles TKService TKV3d TKViewerTest
OpenGlTest 884

### TKD3DHostTest - 66 lines
needs: TKernel TKMath TKDraw TKD3DHost TKService
D3DHostTest 66

### TKViewerTest - 35834 lines
needs: TKGeomBase TKFillet TKBRep TKTopAlgo TKHLR TKernel TKMath TKService TKShHealing TKBool TKPrim TKGeomAlgo TKG2d TKTopTest TKG3d TKOffset TKMesh TKV3d TKDraw
ViewerTest 35834

### TKXSDRAW - 900 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF
XSDRAW 900

### TKDCAF - 25473 lines
needs: TKGeomBase TKBRep TKGeomAlgo TKernel TKMath TKG2d TKG3d TKDraw TKCDF TKV3d TKService TKLCAF TKFillet TKTopAlgo TKPrim TKBool TKBO TKCAF TKVCAF TKViewerTest TKStd TKStdL TKBin TKBinL TKXml TKXmlL
DNaming 8684, DDataStd 8433, DDocStd 2516, DDF 2444, DrawDim 2355, DPrsStd 1041

### TKXDEDRAW - 12853 lines
needs: TKDE TKCDF TKBRep TKXCAF TKernel TKV3d TKMath TKService TKXSBase TKG2d TKCAF TKVCAF TKDraw TKTopAlgo TKLCAF TKG3d TKRWMesh TKDEOBJ TKDEGLTF TKDEPLY TKDESTL TKMesh TKXSDRAW TKDECascade TKDEIGES TKDESTEP TKDCAF TKViewerTest TKBinXCAF TKXmlXCAF TKDEVRML
XDEDRAW 12853

### TKTObjDRAW - 659 lines
needs: TKernel TKCDF TKLCAF TKTObj TKMath TKDraw TKDCAF TKBinTObj TKXmlTObj
TObjDRAW 659

### TKQADraw - 32014 lines
needs: TKBRep TKMath TKernel TKService TKG2d TKDraw TKV3d TKGeomBase TKG3d TKViewerTest TKCDF TKDCAF TKLCAF TKFillet TKTopAlgo TKHLR TKBool TKGeomAlgo TKPrim TKBO TKShHealing TKOffset TKFeat TKCAF TKVCAF TKDEIGES TKXSBase TKMesh TKXCAF TKBinXCAF TKDESTEP TKXSDRAW TKDESTL TKXml TKTObj TKXmlL TKBin TKBinL TKStd TKStdL
QABugs 24706, QANCollection 5072, QADNaming 1657, QADraw 579

### TKIVtkDraw - 3481 lines
needs: TKernel TKBRep TKDraw TKG2d TKG3d TKGeomAlgo TKGeomBase TKMath TKMesh TKService TKTopAlgo TKV3d TKOpenGl TKIVtk
IVtkDraw 3481

### DRAWEXE - 0 lines
needs: TKDraw TKMesh TKShHealing TKTopAlgo TKHLR TKGeomAlgo TKGeomBase TKG2d TKBRep TKMath TKG3d TKernel TKService


### TKXSDRAWDE - 462 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDECascade TKDE TKXSDRAW
XSDRAWDE 462

### TKXSDRAWGLTF - 633 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDEGLTF TKXSDRAW
XSDRAWGLTF 633

### TKXSDRAWIGES - 1029 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKDEIGES TKXSDRAW
XSDRAWIGES 1029

### TKXSDRAWOBJ - 436 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDEOBJ TKXSDRAW
XSDRAWOBJ 436

### TKXSDRAWPLY - 379 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDEPLY TKXSDRAW
XSDRAWPLY 379

### TKXSDRAWSTEP - 1100 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDESTEP TKXSDRAW
XSDRAWSTEP 1100

### TKXSDRAWSTL - 2285 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDESTL TKXSDRAW
XSDRAWSTL 2285

### TKXSDRAWVRML - 442 lines
needs: TKBRep TKV3d TKMath TKernel TKService TKXSBase TKMeshVS TKG3d TKViewerTest TKG2d TKTopAlgo TKGeomBase TKGeomAlgo TKMesh TKDraw TKLCAF TKDCAF TKXCAF TKRWMesh TKDEVRML TKXSDRAW
XSDRAWVRML 442
