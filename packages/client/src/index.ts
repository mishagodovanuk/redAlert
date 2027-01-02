// Typed client for the engine. Independent of Tauri.
import type { ApiError } from "./generated/ApiError";
import type { Request } from "./generated/Request";
import type { Response } from "./generated/Response";
import type { Sample } from "./generated/Sample";
import type { SourcePage } from "./generated/SourcePage";

export type { ApiError } from "./generated/ApiError";
export type { AskedWith } from "./generated/AskedWith";
export type { KnownNumber } from "./generated/KnownNumber";
export type { Offer } from "./generated/Offer";
export type { SourceNumbers } from "./generated/SourceNumbers";
export type { Updates } from "./generated/Updates";
export type { Sample } from "./generated/Sample";
export type { AppInfo } from "./generated/AppInfo";
export type { ErrorCode } from "./generated/ErrorCode";
export type { Auth } from "./generated/Auth";
export type { BackupRow } from "./generated/BackupRow";
export type { Candidate } from "./generated/Candidate";
export type { Candidates } from "./generated/Candidates";
export type { Apart } from "./generated/Apart";
export type { AccountPair } from "./generated/AccountPair";
export type { CommonName } from "./generated/CommonName";
export type { Tied } from "./generated/Tied";
export type { SamePair } from "./generated/SamePair";
export type { SamePairs } from "./generated/SamePairs";
export type { Why } from "./generated/Why";
export type { CaseDetails } from "./generated/CaseDetails";
export type { CaseInfo } from "./generated/CaseInfo";
export type { CaseSummary } from "./generated/CaseSummary";
export type { Change } from "./generated/Change";
export type { ChangeKind } from "./generated/ChangeKind";
export type { Browser } from "./generated/Browser";
export type { BrowserState } from "./generated/BrowserState";
export type { WaitingContent } from "./generated/WaitingContent";
export type { WaitingPage } from "./generated/WaitingPage";
export type { CaptureContent } from "./generated/CaptureContent";
export type { Basis } from "./generated/Basis";
export type { Citable } from "./generated/Citable";
export type { Cited } from "./generated/Cited";
export type { Conclusion } from "./generated/Conclusion";
export type { DrawnEntity } from "./generated/DrawnEntity";
export type { DrawnGraph } from "./generated/DrawnGraph";
export type { DrawnPlace } from "./generated/DrawnPlace";
export type { Exhibit } from "./generated/Exhibit";
export type { Odds } from "./generated/Odds";
export type { OwnText } from "./generated/OwnText";
export type { Report } from "./generated/Report";
export type { ReportBuilt } from "./generated/ReportBuilt";
export type { ReportItem } from "./generated/ReportItem";
export type { ReportView } from "./generated/ReportView";
export type { ShownCapture } from "./generated/ShownCapture";
export type { ShownClaim } from "./generated/ShownClaim";
export type { ShownEvidence } from "./generated/ShownEvidence";
export type { ShownName } from "./generated/ShownName";
export type { ShownRun } from "./generated/ShownRun";
export type { Standing } from "./generated/Standing";
export type { CaptureRow } from "./generated/CaptureRow";
export type { NewCapture } from "./generated/NewCapture";
export type { ClaimRow } from "./generated/ClaimRow";
export type { Confidence } from "./generated/Confidence";
export type { MapTile } from "./generated/MapTile";
export type { CredentialList } from "./generated/CredentialList";
export type { CredentialRow } from "./generated/CredentialRow";
export type { EntityDetails } from "./generated/EntityDetails";
export type { EntityRow } from "./generated/EntityRow";
export type { Flaw } from "./generated/Flaw";
export type { FlawKind } from "./generated/FlawKind";
export type { GraphRow } from "./generated/GraphRow";
export type { JobList } from "./generated/JobList";
export type { JobStatus } from "./generated/JobStatus";
export type { LimitRules } from "./generated/LimitRules";
export type { LinkRow } from "./generated/LinkRow";
export type { ListInfo } from "./generated/ListInfo";
export type { ListRules } from "./generated/ListRules";
export type { PhoneRules } from "./generated/PhoneRules";
export type { ScriptRules } from "./generated/ScriptRules";
export type { ScriptLook } from "./generated/ScriptLook";
export type { ScriptTemplate } from "./generated/ScriptTemplate";
export type { ScriptTrouble } from "./generated/ScriptTrouble";
export type { TemplateAnswer } from "./generated/TemplateAnswer";
export type { Language } from "./generated/Language";
export type { SiteRules } from "./generated/SiteRules";
export type { ListState } from "./generated/ListState";
export type { LocalText } from "./generated/LocalText";
export type { MappingRule } from "./generated/MappingRule";
export type { Held } from "./generated/Held";
export type { Ownership } from "./generated/Ownership";
export type { PercentPath } from "./generated/PercentPath";
export type { Share } from "./generated/Share";
export type { Tie } from "./generated/Tie";
export type { Block } from "./generated/Block";
export type { Detail } from "./generated/Detail";
export type { FileDetail } from "./generated/FileDetail";
export type { FileFact } from "./generated/FileFact";
export type { FileFacts } from "./generated/FileFacts";
export type { GraphFacts } from "./generated/GraphFacts";
export type { GraphSaved } from "./generated/GraphSaved";
export type { GraphTrouble } from "./generated/GraphTrouble";
export type { Misfit } from "./generated/Misfit";
export type { FileNote } from "./generated/FileNote";
export type { FilePart } from "./generated/FilePart";
export type { Outcome } from "./generated/Outcome";
export type { Position } from "./generated/Position";
export type { Draft } from "./generated/Draft";
export type { PageEntity } from "./generated/PageEntity";
export type { PageResult } from "./generated/PageResult";
export type { Pages } from "./generated/Pages";
export type { PagesBy } from "./generated/PagesBy";
export type { Preview } from "./generated/Preview";
export type { Quota } from "./generated/Quota";
export type { LeftOut } from "./generated/LeftOut";
export type { Recipe } from "./generated/Recipe";
export type { RecipePlan } from "./generated/RecipePlan";
export type { RecipeRow } from "./generated/RecipeRow";
export type { RecipeStatus } from "./generated/RecipeStatus";
export type { NameMeans } from "./generated/NameMeans";
export type { NameRule } from "./generated/NameRule";
export type { Problem } from "./generated/Problem";
export type { ReplyText } from "./generated/ReplyText";
export type { RunRow } from "./generated/RunRow";
export type { RunChanges } from "./generated/RunChanges";
export type { Difference } from "./generated/Difference";
export type { Named } from "./generated/Named";
export type { Said } from "./generated/Said";
export type { Release } from "./generated/Release";
export type { RevisionRow } from "./generated/RevisionRow";
export type { OnlineMap } from "./generated/OnlineMap";
export type { Route } from "./generated/Route";
export type { Saved } from "./generated/Saved";
export type { SourceEntry } from "./generated/SourceEntry";
export type { SourceRecord } from "./generated/SourceRecord";
export type { SourceRequest } from "./generated/SourceRequest";
export type { SourceRow } from "./generated/SourceRow";
export type { RequestBody } from "./generated/RequestBody";
export type { SaysRule } from "./generated/SaysRule";
export type { SourcePage } from "./generated/SourcePage";
export type { TypedValue } from "./generated/TypedValue";
export type { ServerLookup } from "./generated/ServerLookup";
export type { SourceKind } from "./generated/SourceKind";
export type { Support } from "./generated/Support";
export type { TestFinding } from "./generated/TestFinding";
export type { TestReport } from "./generated/TestReport";
export type { BadRow } from "./generated/BadRow";
export type { Column } from "./generated/Column";
export type { RowFlaw } from "./generated/RowFlaw";
export type { Separator } from "./generated/Separator";
export type { Connections } from "./generated/Connections";
export type { PathScope } from "./generated/PathScope";
export type { Period } from "./generated/Period";
export type { DateFlaw } from "./generated/DateFlaw";
export type { DateRead } from "./generated/DateRead";
export type { KnownDate } from "./generated/KnownDate";
export type { Within } from "./generated/Within";
export type { Step } from "./generated/Step";
export type { Dated } from "./generated/Dated";
export type { Timeline } from "./generated/Timeline";
export type { Place } from "./generated/Place";
export type { Places } from "./generated/Places";
export type { Point } from "./generated/Point";
export type { Precision } from "./generated/Precision";
export type { Structure } from "./generated/Structure";
export type { Way } from "./generated/Way";
export type { Table } from "./generated/Table";
export type { TablePlan } from "./generated/TablePlan";
export type { TablePreview } from "./generated/TablePreview";
export type { TableSaved } from "./generated/TableSaved";
export type { Common } from "./generated/Common";
export type { Dates } from "./generated/Dates";
export type { Dismissal } from "./generated/Dismissal";
export type { Insight } from "./generated/Insight";
export type { Insights } from "./generated/Insights";
export type { Label } from "./generated/Label";
export type { LabelBy } from "./generated/LabelBy";
export type { Rule } from "./generated/Rule";
export type { RuleRow } from "./generated/RuleRow";
export type { Thing } from "./generated/Thing";
export type { When } from "./generated/When";
export type { Request, Response };

export type Op = Request["op"];
export type Answer<O extends Op> = Extract<Response, { op: O }>["data"];

/** Sends an operation. Rejects with an ApiError. */
export type Transport = (request: Request) => Promise<Response>;

export class ApiFailure extends Error {
  readonly code: ApiError["code"] | "unavailable";
  /** Validation errors by field, otherwise empty. */
  readonly flaws: NonNullable<ApiError["flaws"]>;
  constructor(cause: unknown) {
    const code = isApiError(cause) ? cause.code : "unavailable";
    super(code, { cause });
    this.name = "ApiFailure";
    this.code = code;
    this.flaws = (isApiError(cause) && cause.flaws) || [];
  }
}

function isApiError(x: unknown): x is ApiError {
  return typeof x === "object" && x !== null && "code" in x && typeof x.code === "string";
}

/** Functions of the desktop shell. */
export type Shell = {
  openPage(source: string, input: Sample | null, page: SourcePage): Promise<void>;
  /** Opens an address that a source gave. */
  openClaim(claim: number): Promise<void>;
  /** Opens the homepage of the tile provider. */
  openCredit(): Promise<void>;
  /** Opens the page with all versions of the app. */
  openReleases(): Promise<void>;
  /** Set if there are unsaved changes. Closing the window then calls `onClose` instead. */
  keepOpen(on: boolean): Promise<void>;
  /** Closes without asking. */
  close(): Promise<void>;
  onClose(does: () => void): void;
};

export class Client {
  readonly #send: Transport;
  /** Missing in a plain browser. */
  readonly shell: Shell | undefined;
  constructor(send: Transport, shell?: Shell) {
    this.#send = send;
    this.shell = shell;
  }

  async openPage(source: string, input: Sample | null, page: SourcePage): Promise<void> {
    if (!this.shell) throw new ApiFailure(undefined);
    try {
      await this.shell.openPage(source, input, page);
    } catch (cause) {
      throw new ApiFailure(cause);
    }
  }

  async openClaim(claim: number): Promise<void> {
    if (!this.shell) throw new ApiFailure(undefined);
    try {
      await this.shell.openClaim(claim);
    } catch (cause) {
      throw new ApiFailure(cause);
    }
  }

  async openReleases(): Promise<void> {
    if (!this.shell) throw new ApiFailure(undefined);
    try {
      await this.shell.openReleases();
    } catch (cause) {
      throw new ApiFailure(cause);
    }
  }

  async openCredit(): Promise<void> {
    if (!this.shell) throw new ApiFailure(undefined);
    try {
      await this.shell.openCredit();
    } catch (cause) {
      throw new ApiFailure(cause);
    }
  }

  async call<O extends Op>(request: Extract<Request, { op: O }>): Promise<Answer<O>> {
    let response: Response;
    try {
      response = await this.#send(request);
    } catch (cause) {
      throw new ApiFailure(cause);
    }
    if (response.op !== request.op) throw new ApiFailure(response);
    return response.data as Answer<O>;
  }
}
